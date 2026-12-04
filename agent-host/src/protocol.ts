// The messages between the Rust core and this host: one JSON object per line, core → host on stdin,
// host → core on stdout. Nothing else may be written to stdout; logs go to stderr.
// The Rust side mirrors these in src-tauri/src/host/protocol.rs. Bump PROTOCOL when either changes.

export const PROTOCOL = 11

export type AskPolicy = 'never' | 'before-writes' | 'every-action'

export interface AgentSpec {
  model: string
  ask: AskPolicy
  /** Tools the agent may use; empty means Claude Code's defaults */
  tools: string[]
  /** MCP servers the agent may use, by their name in Claude Code; empty removes every MCP tool */
  mcp: string[]
  instructions: string | null
  /** The run's board: no tools, reading only, or reading and posting */
  board: BoardAccess
  /** The agent types it may ask with ask_agent; none: no such tool */
  colleagues: { id: string; description: string | null }[]
  /**
   * Its stop rules (a team member's, a question's, or its agent type's): turns of its session, its budget, minutes of
   * work (waiting for a person aside). Each one null: no such limit
   */
  limits: { maxTurns: number | null; budgetUsd: number | null; minutes: number | null } | null
  /** Tools that change things are refused (a team member that isn't the writer) */
  readOnly: boolean
  /** In a team step: wait_for_note, and finish for the lead */
  team: { lead: boolean; members: string[] } | null
  /** Shell commands it runs without asking, whatever its policy (`git diff *`); see bash.ts */
  allowBash: string[]
  /**
   * Load only the user's Claude Code settings, not the folder's, and run none of the repository's git hooks
   * (git-env.ts): a pull request's checkout is someone else's code
   */
  userSettingsOnly: boolean
  /** Its step reports each problem it finds with report_finding */
  findings: boolean
  /** Reads only inside its folder, and no MCP server is even started (a question); see paths.ts */
  folderOnly: boolean
}

/** One problem a reviewing agent reports; the core checks it (src-tauri/src/engine/findings.rs) */
export interface Finding {
  severity: 'high' | 'medium' | 'low'
  title: string
  file?: string
  line?: number
  endLine?: number
  body: string
  suggestion?: string
}

export type BoardAccess = 'off' | 'read' | 'post'

/** The JSON schema of a step's output, when it asks for one */
export type JsonSchema = Record<string, unknown>

export type CoreMessage =
  | { type: 'job.start'; jobId: string; cwd: string; prompt: string; agent: AgentSpec; outputSchema: JsonSchema | null }
  | { type: 'job.resume'; jobId: string; cwd: string; sdkSessionId: string; prompt: string; agent: AgentSpec; outputSchema: JsonSchema | null }
  /** A new session from a copy of `sdkSessionId` (a question about a job's work): that session stays as it was */
  | { type: 'job.fork'; jobId: string; cwd: string; sdkSessionId: string; prompt: string; agent: AgentSpec }
  | { type: 'job.stop'; jobId: string }
  /** A person's message to a running job's agent: it reads it at its next turn */
  | { type: 'job.say'; jobId: string; text: string }
  | { type: 'tool.answer'; askId: string; behavior: 'allow' | 'deny'; message?: string }
  | { type: 'board.answer'; requestId: string; text: string; error: boolean }
  | { type: 'colleague.answer'; requestId: string; text: string; error: boolean }
  /** A review of an agent type: one session with no tools at all, whose answer follows `schema` */
  | { type: 'review.start'; reviewId: string; model: string; system: string; prompt: string; schema: JsonSchema }
  | { type: 'review.stop'; reviewId: string }

export type HostMessage =
  | { type: 'host.ready'; protocol: number; sdk: string; claudeCode: string }
  | { type: 'host.error'; message: string }
  | { type: 'job.started'; jobId: string; sdkSessionId: string }
  | { type: 'job.message'; jobId: string; message: unknown }
  | {
      type: 'job.ended'
      jobId: string
      result: 'success' | 'error' | 'stopped'
      output: string | null
      costUsd: number | null
      error?: string
      /** The structured output, when the job had an output schema */
      data?: unknown
    }
  | { type: 'tool.ask'; askId: string; jobId: string; toolName: string; input: unknown }
  /** job.say came after the job had ended (or for a job this host doesn't run): the core resumes the session instead */
  | { type: 'job.sayMissed'; jobId: string; text: string }
  | { type: 'board.post'; requestId: string; jobId: string; message: string; to?: string }
  | { type: 'board.read'; requestId: string; jobId: string; since?: number }
  | { type: 'colleague.ask'; requestId: string; jobId: string; agentType: string; question: string }
  | { type: 'board.wait'; requestId: string; jobId: string }
  | { type: 'team.finish'; requestId: string; jobId: string; summary: string }
  | { type: 'finding.report'; requestId: string; jobId: string; finding: Finding }
  /** A review's answer (`data`, following its schema), or why there is none */
  | { type: 'review.ended'; reviewId: string; result: 'success' | 'error' | 'stopped'; data?: unknown; costUsd: number | null; error?: string }
