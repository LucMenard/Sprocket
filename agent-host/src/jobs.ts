// One Agent SDK session per job. The policy of the job's agent type decides which tool calls are
// sent to the core as tool asks.
import { randomUUID } from 'node:crypto'
import { query, type CanUseTool, type HookCallback, type Options, type PermissionResult, type SDKUserMessage } from '@anthropic-ai/claude-agent-sdk'
import { allowedBashCall } from './bash.ts'
import { noHooksFolder, withoutGitHooks } from './git-env.ts'
import { outsideFolder } from './paths.ts'
import { readsOnlyCall } from './reads.ts'
import { BOARD_SERVER, boardServer, BoardRequests, isBoardTool, needsServer } from './board.ts'
import type { AgentSpec, CoreMessage, HostMessage, JsonSchema } from './protocol.ts'

/** Tools that only read: "before-writes" lets them through without asking. */
const READ_ONLY = new Set(['Read', 'Grep', 'Glob', 'LS', 'WebSearch', 'WebFetch', 'ToolSearch', 'TodoWrite'])
/** How the agent hands over a JSON output: never worth asking about */
const STRUCTURED_OUTPUT = 'StructuredOutput'
/** MCP tools whose name says they only read: `mcp__Atlassian2__getJiraIssue`, `…__searchConfluence` */
const MCP_READ = /^(get|list|search|read|fetch|find|query|lookup|discover|view|describe)|UserInfo$/i

/** `mcp__<server>__<tool>`: the server's name as Claude Code writes it (spaces and dots become `_`). */
function mcpParts(toolName: string): { server: string; tool: string } | null {
  const match = /^mcp__(.+?)__(.+)$/.exec(toolName)
  return match ? { server: match[1], tool: match[2] } : null
}

const normalize = (server: string) => server.replace(/[^A-Za-z0-9_-]/g, '_')

export function isReadOnly(toolName: string): boolean {
  const mcp = mcpParts(toolName)
  return mcp ? MCP_READ.test(mcp.tool) : READ_ONLY.has(toolName)
}

export function mcpAllowed(toolName: string, servers: string[]): boolean {
  const mcp = mcpParts(toolName)
  return !mcp || mcp.server === BOARD_SERVER || servers.some((s) => normalize(s) === mcp.server)
}

export interface HostConfig {
  /** Always set, so the dev build and the bundled exe run the same Claude Code */
  claudePath: string
  settingSources: Array<'user' | 'project' | 'local'>
}

type Send = (message: HostMessage) => void

/** What the person says to a job's agent, the first prompt included: the session's input, as a stream so more can come. */
export class Inbox implements AsyncIterable<SDKUserMessage> {
  private readonly queue: SDKUserMessage[] = []
  private wake: (() => void) | null = null
  private closed = false

  constructor(prompt: string) {
    this.queue.push(Inbox.message(prompt, 'later'))
  }

  static message(text: string, priority: 'next' | 'later'): SDKUserMessage {
    return { type: 'user', message: { role: 'user', content: text }, parent_tool_use_id: null, priority }
  }

  get open() {
    return !this.closed
  }

  /** False once closed: the message wasn't taken. */
  push(text: string): boolean {
    if (this.closed) return false
    this.queue.push(Inbox.message(text, 'next'))
    this.wake?.()
    return true
  }

  /** Ends the input, so the session ends; returns what the session hadn't read yet. */
  close(): string[] {
    this.closed = true
    const unread = this.queue.splice(0).map((m) => (typeof m.message.content === 'string' ? m.message.content : ''))
    this.wake?.()
    return unread
  }

  async *[Symbol.asyncIterator](): AsyncIterator<SDKUserMessage> {
    while (true) {
      const next = this.queue.shift()
      if (next) {
        yield next
        continue
      }
      if (this.closed) return
      await new Promise<void>((resolve) => (this.wake = resolve))
      this.wake = null
    }
  }
}

export class Jobs {
  private readonly running = new Map<string, AbortController>()
  private readonly inboxes = new Map<string, Inbox>()
  private readonly asks = new Map<string, (result: PermissionResult) => void>()
  /** Tool asks waiting for a person, by job: a team member's time limit doesn't run meanwhile */
  private readonly asking = new Map<string, number>()
  private readonly board: BoardRequests

  constructor(
    private readonly config: HostConfig,
    private readonly send: Send,
  ) {
    this.board = new BoardRequests(send)
  }

  handle(message: CoreMessage) {
    switch (message.type) {
      case 'job.start':
        return void this.run(message.jobId, message.cwd, message.prompt, message.agent, message.outputSchema)
      case 'job.resume':
        return void this.run(message.jobId, message.cwd, message.prompt, message.agent, message.outputSchema, message.sdkSessionId)
      case 'job.fork':
        return void this.run(message.jobId, message.cwd, message.prompt, message.agent, null, message.sdkSessionId, true)
      case 'job.stop':
        return this.running.get(message.jobId)?.abort()
      case 'job.say':
        return this.say(message.jobId, message.text)
      case 'board.answer':
      case 'colleague.answer':
        return this.board.answer(message.requestId, { text: message.text, error: message.error })
      case 'tool.answer': {
        const resolve = this.asks.get(message.askId)
        this.asks.delete(message.askId)
        return resolve?.(
          message.behavior === 'allow'
            ? { behavior: 'allow' }
            : { behavior: 'deny', message: message.message ?? 'Denied in Sprocket' },
        )
      }
    }
  }

  /** Hands a person's message to a running job's agent, and shows it in its transcript; too late, the core hears so. */
  private say(jobId: string, text: string) {
    const inbox = this.inboxes.get(jobId)
    if (!inbox?.push(text)) {
      this.send({ type: 'job.sayMissed', jobId, text })
      return
    }
    this.send({ type: 'job.message', jobId, message: { ...Inbox.message(text, 'next'), sprocket: 'you' } })
  }

  /** Stops every job, for when the core goes away. */
  stopAll() {
    this.board.failAll()
    for (const controller of this.running.values()) controller.abort()
  }

  private askCore(jobId: string, toolName: string, input: unknown, signal: AbortSignal): Promise<PermissionResult> {
    const askId = randomUUID()
    this.asking.set(jobId, (this.asking.get(jobId) ?? 0) + 1)
    const done = () => this.asking.set(jobId, Math.max(0, (this.asking.get(jobId) ?? 1) - 1))
    return new Promise<PermissionResult>((resolve) => {
      this.asks.set(askId, resolve)
      signal.addEventListener('abort', () => {
        this.asks.delete(askId)
        resolve({ behavior: 'deny', message: 'The job was stopped' })
      })
      this.send({ type: 'tool.ask', askId, jobId, toolName, input })
    }).finally(done)
  }

  private options(
    jobId: string,
    cwd: string,
    agent: AgentSpec,
    abortController: AbortController,
    schema: JsonSchema | null,
    resume?: string,
    fork = false,
  ): Options {
    // A member that isn't the team's writer: only what reads, beside Sprocket's own tools and MCP servers
    // A shell command the agent type lets through (`allowBash`): it only reads, so it is never asked about
    const allowedCommand = (toolName: string, input: unknown) => toolName === 'Bash' && allowedBashCall(input, agent.allowBash)
    // A tool that reads, or a shell command that only reads (`git diff … | head`): what "before-writes" lets through
    const reads = (toolName: string, input: unknown) => isReadOnly(toolName) || (toolName === 'Bash' && readsOnlyCall(input, !agent.userSettingsOnly && !agent.folderOnly))
    const refused = (toolName: string, input: unknown) =>
      agent.readOnly && !toolName.startsWith('mcp__') && toolName !== STRUCTURED_OUTPUT && !reads(toolName, input) && !allowedCommand(toolName, input)
    // A question reads only in its folder: what the code under review asks for elsewhere stays unread
    const leaves = (toolName: string, input: unknown) => (agent.folderOnly ? outsideFolder(toolName, input, cwd) : null)
    const canUseTool: CanUseTool = async (toolName, input, { signal }) => {
      const away = leaves(toolName, input)
      if (away) return { behavior: 'deny', message: away }
      if (refused(toolName, input)) return { behavior: 'deny', message: 'In this team, another member changes files: tell it on the board' }
      if (agent.ask === 'never' || toolName === STRUCTURED_OUTPUT || isBoardTool(toolName) || allowedCommand(toolName, input)) {
        return { behavior: 'allow', updatedInput: input }
      }
      if (agent.ask === 'before-writes' && reads(toolName, input)) return { behavior: 'allow', updatedInput: input }
      return this.askCore(jobId, toolName, input, signal)
    }
    // Runs before Claude Code's own permission rules. It refuses MCP servers the agent type doesn't
    // list (allow rules in the user's settings would otherwise let them through), and for
    // "every-action" turns every call into a prompt, since canUseTool only hears about calls that prompt.
    const preToolUse: HookCallback = async (hookInput) => {
      const toolName = 'tool_name' in hookInput ? hookInput.tool_name : ''
      const toolInput = 'tool_input' in hookInput ? hookInput.tool_input : undefined
      const away = leaves(toolName, toolInput)
      if (away) {
        return { hookSpecificOutput: { hookEventName: 'PreToolUse', permissionDecision: 'deny', permissionDecisionReason: away } }
      }
      if (refused(toolName, toolInput)) {
        return {
          hookSpecificOutput: {
            hookEventName: 'PreToolUse',
            permissionDecision: 'deny',
            permissionDecisionReason: 'In this team, another member changes files: tell it on the board',
          },
        }
      }
      if (!mcpAllowed(toolName, agent.mcp)) {
        return {
          hookSpecificOutput: {
            hookEventName: 'PreToolUse',
            permissionDecision: 'deny',
            permissionDecisionReason: 'This agent may not use that MCP server',
          },
        }
      }
      const ours = toolName === STRUCTURED_OUTPUT || isBoardTool(toolName) || allowedCommand(toolName, toolInput)
      // On a pull request, the user's own allow rules don't let a call through unasked: everything but reading goes
      // to canUseTool, so the agent type's policy decides
      const askAnyway = agent.ask === 'every-action' || (agent.userSettingsOnly && !reads(toolName, toolInput))
      if (askAnyway && !ours) {
        return { hookSpecificOutput: { hookEventName: 'PreToolUse', permissionDecision: 'ask' } }
      }
      return {}
    }

    return {
      cwd,
      abortController,
      pathToClaudeCodeExecutable: this.config.claudePath,
      mcpServersDelivery: 'initialize',
      // A pull request's checkout is someone else's code: its .claude/ settings, hooks and CLAUDE.md stay out
      settingSources: agent.userSettingsOnly ? this.config.settingSources.filter((s) => s === 'user') : this.config.settingSources,
      // Nor do its git hooks run: git fires them even for `git status` and `git diff` (git-env.ts). A ticket's
      // worktree keeps the project's hooks, and the host's environment as it is
      ...(agent.userSettingsOnly ? { env: withoutGitHooks(process.env, noHooksFolder()) } : {}),
      permissionMode: 'default',
      model: agent.model,
      canUseTool,
      ...(agent.tools.length ? { tools: agent.tools } : {}),
      // The board and ask_agent are our own MCP server, in this process
      ...(needsServer(agent) ? { mcpServers: { [BOARD_SERVER]: boardServer(jobId, agent, this.board) } } : {}),
      // No MCP server listed: the user's aren't even loaded, which also saves their context
      // A question doesn't even start the folder's or the user's MCP servers
      ...(agent.mcp.length
        ? {}
        : agent.folderOnly
          ? { strictMcpConfig: true, disallowedTools: ['mcp__*'] }
          : needsServer(agent)
            ? { strictMcpConfig: true }
            : { disallowedTools: ['mcp__*'] }),
      ...(agent.instructions
        ? { systemPrompt: { type: 'preset', preset: 'claude_code', append: agent.instructions } }
        : {}),
      hooks: { PreToolUse: [{ hooks: [preToolUse] }] },
      ...(schema ? { outputFormat: { type: 'json_schema', schema } } : {}),
      ...(agent.limits?.maxTurns != null ? { maxTurns: agent.limits.maxTurns } : {}),
      ...(agent.limits?.budgetUsd != null ? { maxBudgetUsd: agent.limits.budgetUsd } : {}),
      // A fork starts a session of its own from a copy: the job it comes from keeps its session as it was
      ...(resume ? { resume, ...(fork ? { forkSession: true } : {}) } : {}),
      stderr: (line) => process.stderr.write(`[${jobId}] ${line}\n`),
    }
  }

  private async run(jobId: string, cwd: string, prompt: string, agent: AgentSpec, schema: JsonSchema | null, resume?: string, fork = false) {
    if (this.running.has(jobId)) return
    const abortController = new AbortController()
    this.running.set(jobId, abortController)
    // Streaming input: the person can say more while it works
    const inbox = new Inbox(prompt)
    this.inboxes.set(jobId, inbox)
    let started = false
    let ended = false
    // Its minutes: counted while it works, not while a person is asked something
    let timedOut = false
    let worked = 0
    const minutes = agent.limits?.minutes ?? null
    const clock =
      minutes != null
        ? setInterval(() => {
            if ((this.asking.get(jobId) ?? 0) > 0) return
            worked += 5
            if (worked >= minutes * 60) {
              timedOut = true
              abortController.abort()
            }
          }, 5000)
        : undefined
    try {
      for await (const message of query({ prompt: inbox, options: this.options(jobId, cwd, agent, abortController, schema, resume, fork) })) {
        if (!started && message.type === 'system' && message.subtype === 'init') {
          started = true
          this.send({ type: 'job.started', jobId, sdkSessionId: message.session_id })
        }
        this.send({ type: 'job.message', jobId, message })
        if (message.type === 'result') {
          // A message the person sent is still to be answered: that turn's result is the one that ends the job
          if ((message.queued_turn_count ?? 0) > 0 && inbox.open) continue
          if (ended) continue
          ended = true
          // Nothing more goes in, so the session ends; what it hadn't read yet goes back to the core, after the end
          const unread = inbox.close()
          const ok = message.subtype === 'success'
          this.send({
            type: 'job.ended',
            jobId,
            result: ok ? 'success' : 'error',
            output: ok ? message.result : null,
            costUsd: message.total_cost_usd,
            ...(ok && message.structured_output !== undefined ? { data: message.structured_output } : {}),
            ...(ok ? {} : { error: message.subtype }),
          })
          for (const text of unread) this.send({ type: 'job.sayMissed', jobId, text })
        }
      }
      // The session ended without a result: the job must still end, or it would hold its run forever
      if (!ended) {
        ended = true
        this.endWithoutResult(jobId, abortController, timedOut, 'The agent session ended without a result')
      }
    } catch (error) {
      // The SDK can throw after a result it already gave (a limit reached): that job has ended once already
      if (!ended) this.endWithoutResult(jobId, abortController, timedOut, String(error))
    } finally {
      if (clock) clearInterval(clock)
      inbox.close()
      this.inboxes.delete(jobId)
      this.asking.delete(jobId)
      this.running.delete(jobId)
    }
  }

  private endWithoutResult(jobId: string, abortController: AbortController, timedOut: boolean, why: string) {
    if (timedOut) {
      this.send({ type: 'job.ended', jobId, result: 'error', output: null, costUsd: null, error: 'error_time_limit' })
      return
    }
    const stopped = abortController.signal.aborted
    this.send({ type: 'job.ended', jobId, result: stopped ? 'stopped' : 'error', output: null, costUsd: null, ...(stopped ? {} : { error: why }) })
  }
}
