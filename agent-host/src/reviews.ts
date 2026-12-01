// A review: one Agent SDK session that reads what the core put in its prompt and answers in JSON.
// It gets nothing else: no built-in tool, no MCP server, no settings file (so no CLAUDE.md), no saved session.
import { tmpdir } from 'node:os'
import { query, type CanUseTool, type Options } from '@anthropic-ai/claude-agent-sdk'
import { Inbox, type HostConfig } from './jobs.ts'
import type { HostMessage, JsonSchema } from './protocol.ts'

/** How the session hands over its JSON answer: the one call a review may make */
const STRUCTURED_OUTPUT = 'StructuredOutput'
/** The answer takes a turn or two; more means the session is doing something else */
const MAX_TURNS = 4

type Ended = Omit<Extract<HostMessage, { type: 'review.ended' }>, 'type' | 'reviewId'>

export class Reviews {
  private readonly running = new Map<string, AbortController>()

  constructor(
    private readonly config: HostConfig,
    private readonly send: (message: HostMessage) => void,
  ) {}

  stop(reviewId: string) {
    this.running.get(reviewId)?.abort()
  }

  /** Stops every review, for when the core goes away. */
  stopAll() {
    for (const controller of this.running.values()) controller.abort()
  }

  async start(reviewId: string, model: string, system: string, prompt: string, schema: JsonSchema) {
    if (this.running.has(reviewId)) return
    const abortController = new AbortController()
    this.running.set(reviewId, abortController)
    // With no tool to call, this only ever hears about the answer itself; anything else is refused
    const canUseTool: CanUseTool = async (toolName, input) =>
      toolName === STRUCTURED_OUTPUT ? { behavior: 'allow', updatedInput: input } : { behavior: 'deny', message: 'A review uses no tools' }
    const options: Options = {
      // Not a repository: there is nothing here for it to read
      cwd: tmpdir(),
      abortController,
      pathToClaudeCodeExecutable: this.config.claudePath,
      model,
      tools: [],
      disallowedTools: ['mcp__*'],
      strictMcpConfig: true,
      settingSources: [],
      // No memory of earlier sessions in this folder, read or written
      settings: { autoMemoryEnabled: false },
      systemPrompt: system,
      outputFormat: { type: 'json_schema', schema },
      persistSession: false,
      permissionMode: 'default',
      canUseTool,
      maxTurns: MAX_TURNS,
      stderr: (line) => process.stderr.write(`[review ${reviewId}] ${line}\n`),
    }
    // Streaming input, as the SDK wants for canUseTool; closed at the answer so the session ends
    const inbox = new Inbox(prompt)
    let ended = false
    const end = (message: Ended) => {
      if (ended) return
      ended = true
      inbox.close()
      this.send({ type: 'review.ended', reviewId, ...message })
    }
    try {
      for await (const message of query({ prompt: inbox, options })) {
        // The session says what it was given. Anything beyond the answer itself, and the review doesn't run
        if (message.type === 'system' && message.subtype === 'init') {
          const given = [...message.tools.filter((tool) => tool !== STRUCTURED_OUTPUT), ...message.mcp_servers.map((server) => `MCP server ${server.name}`)]
          if (given.length > 0) {
            end({ result: 'error', costUsd: null, error: `The review's session was given what it must not have: ${given.join(', ')}` })
            abortController.abort()
          }
          continue
        }
        if (message.type !== 'result') continue
        if (message.subtype !== 'success') end({ result: 'error', costUsd: message.total_cost_usd, error: message.subtype })
        else if (message.structured_output === undefined) end({ result: 'error', costUsd: message.total_cost_usd, error: 'The review gave no answer in the form asked' })
        else end({ result: 'success', costUsd: message.total_cost_usd, data: message.structured_output })
      }
      // The session ended without a result: the review must still end, or the core would wait for it
      end(this.withoutResult(abortController, 'The review ended without an answer'))
    } catch (error) {
      end(this.withoutResult(abortController, String(error)))
    } finally {
      inbox.close()
      this.running.delete(reviewId)
    }
  }

  private withoutResult(abortController: AbortController, why: string): Ended {
    return abortController.signal.aborted ? { result: 'stopped', costUsd: null } : { result: 'error', costUsd: null, error: why }
  }
}
