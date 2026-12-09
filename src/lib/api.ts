import { invoke } from '@tauri-apps/api/core'

/** Errors from the Rust side arrive as `{ kind, message }`. */
export interface AppError {
  kind: string
  message: string
}

export type HostState =
  | { state: 'starting' }
  | { state: 'ready'; protocol: number; sdk: string; claudeCode: string }
  | { state: 'failed'; message: string }
  | { state: 'stopped' }

export interface AppStatus {
  version: string
  /** `127.0.0.1:<port>`, or null when the API couldn't start */
  apiAddress: string | null
  apiError: string | null
  host: HostState
  dataDir: string
}

export type AskPolicy = 'never' | 'before-writes' | 'every-action'

export interface AgentType {
  id: string
  description: string | null
  model: string
  ask: AskPolicy
  /** Claude Code's tools it may use; all of them when empty */
  tools: string[]
  /** MCP servers it may use; none when empty */
  mcp: string[]
  instructions: string | null
  /** May post to its run's board (it can always read it) */
  board: boolean
  /** May ask other agent types a question (ask_agent) */
  colleagues: boolean
  /** Shell commands it runs without asking (`git diff *`); the editor keeps them as they are */
  allowBash: string[]
  /** A shared agent type (agents/<id>.yaml), or one defined in a workflow file */
  shared: boolean
  /** When each of its sessions stops; each left out: Claude Code's own limit */
  limits: AgentLimits
}

export interface AgentLimits {
  maxTurns?: number | null
  budgetUsd?: number | null
  /** Minutes of work, waiting for a person aside */
  minutes?: number | null
}

export interface SharedAgent extends AgentType {
  file: string
}

export interface AgentList {
  agents: SharedAgent[]
  problems: WorkflowProblem[]
}

/** What the agent type editor saves */
export type AgentDraft = Pick<AgentType, 'description' | 'model' | 'ask' | 'tools' | 'mcp' | 'instructions' | 'board' | 'colleagues' | 'allowBash' | 'limits'>

/** What the workflow editor saves; the workflow's own agent types are kept from its file */
export interface WorkflowDraft {
  name: string
  description: string
  offerInTracket: boolean
  /** Offered in LeafDiff, on a pull request; steps read it as `{{ pr.number }}` and so on */
  offerForPullRequests: boolean
  /** Runs what someone asks in words (Tracket's "Ask an agent"), read as `{{ request }}` */
  forRequests: boolean
  maxParallelRuns: number
  /** A board its runs' agents and people share */
  board: boolean
  steps: WorkflowStep[]
  /** Nodes placed by hand in the editor, by step id (and `$trigger`, `$end`) */
  layout: Record<string, Point>
  /** Who the steps may ask with ask_agent, and how many times a step may */
  colleagues: Colleagues
  /** The most a team step may use */
  teamLimits: TeamLimits
  /** What else starts it: schedules, other workflows ending, a webhook */
  triggers: Trigger[]
  /**
   * The editor's own: chains of nodes no link reaches, after a link was deleted. Never saved: the editor won't
   * save while there are any.
   */
  loose: WorkflowStep[][]
  /** The editor's own: links deleted that only followed from the others (`from>to`); never saved either */
  cut: string[]
  /** The editor's own: links drawn that the workflow can't hold (`from>to`); saving waits until they go */
  extra: string[]
}

export interface Colleagues {
  canAsk: string[]
  maxAsks: number
}

export interface Point {
  x: number
  y: number
}

export type StepKind = 'agent' | 'approval' | 'action' | 'condition' | 'forEach' | 'parallel' | 'team' | 'launch' | 'switch' | 'script'
export type OutputType = 'text' | 'number' | 'yes/no' | 'list'
export type ActionKind = 'comment' | 'status' | 'slack' | 'other'

export interface StepAction {
  do: ActionKind
  /** The message (or, for `other`, what to do); `{{ … }}` is filled in */
  text?: string
  /** The status, or the Slack channel */
  to?: string | null
}

/**
 * A step of a workflow. Which fields count depends on `kind`; the others are left empty.
 * Conditions hold their branches (`then`, `else`) and loops their steps (`steps`).
 */
export interface WorkflowStep {
  id: string
  kind: StepKind
  /** The agent type that does an agent step or an action */
  agent: string | null
  instructions: string | null
  /** For agent steps, what the agent gets (`steps.plan.output`); for approvals, the summary shown */
  input: string | null
  onReject: string | null
  /** An agent step's JSON output fields; none: it answers in text */
  output: { name: string; type: OutputType }[]
  /** An agent step that reports each problem it finds with report_finding (a review) */
  findings?: boolean
  action: StepAction | null
  if: string | null
  then: WorkflowStep[]
  else: WorkflowStep[]
  forEach: string | null
  /** The name of a loop's item, `item` by default */
  as: string | null
  parallel: number
  onItemFailure: 'stop' | 'continue'
  steps: WorkflowStep[]
  /** A parallel group's branches: they run at the same time, and the next step waits for all of them */
  branches: WorkflowStep[][]
  /** A team step: agent types working on it together over the board */
  team: Team | null
  /** A launch step: the workflow it runs on the same ticket, by its id; `input` is what that run is asked */
  launch: string | null
  /** A launch step's ticket (`{{ subtask }}`, giving `SIS-301` or `SIS-301 Its title`); none: the run's own */
  ticket: string | null
  /** A switch's expression: its value picks the case of that name (in `branches`, same order), else `else` (the default) */
  switch: string | null
  cases: string[]
  /** A script step's shell and text; `input` goes to its stdin. Gives `exit_code`, `stdout` and `stderr` */
  script?: StepScript | null
}

export type Shell = 'bash' | 'python'

export interface StepScript {
  shell: Shell
  /** Run as written: values from the run reach it through `env` and stdin, never in the text */
  run: string
  /** Stopped and failed after this long; 10 when null */
  minutes?: number | null
  /** Environment variables, each a template (`{{ steps.plan.output.branch }}`) */
  env?: Record<string, string>
}

export interface TeamLimits {
  /** Turns of each member's session */
  maxTurns: number
  /** Dollars each member may spend */
  budgetUsd: number
  /** Minutes each member may work; waiting for a person doesn't count */
  minutes: number
}

export interface Team {
  members: string[]
  /** The member that ends the step, with finish(summary) */
  lead: string
  /** The one member that may change files; null: nobody does */
  writer: string | null
  goal: string
  limits: TeamLimits
}

/** After another workflow's run: which ends start this one (null: `passed`) */
export type AfterWhen = 'passed' | 'failed' | 'ended'

/**
 * Something that starts a workflow by itself: exactly one of `schedule` (five cron fields, this computer's time),
 * `after` (another workflow's id) and `webhook`. A schedule or a webhook works in `folder`, with no Jira ticket.
 */
export interface Trigger {
  schedule?: string | null
  after?: string | null
  when?: AfterWhen | null
  webhook?: boolean
  folder?: string | null
  /** What the run is asked; after another workflow, that run's request when empty */
  request?: string | null
  /** Turned off: kept, but it starts nothing */
  off?: boolean
}

/** A trigger as it went: a schedule's next times, and what its last try started. */
export interface TriggerStatus {
  next: string[]
  triedAt: string | null
  runId: string | null
  runNumber: number | null
  runState: RunState | null
  error: string | null
}

/** The settings the core acts on; Start with Windows is Windows' own (getAutostart) */
export interface CoreSettings {
  /** Closing the window hides it, and runs go on; off: closing it quits */
  keepRunning: boolean
  notifyWaiting: boolean
  notifyFailed: boolean
  notifyPassed: boolean
  /** The most one run may spend; none: no such limit */
  runBudgetUsd?: number | null
  allowTracket: boolean
  allowLeafDiff: boolean
}

export interface Workflow {
  id: string
  name: string
  /** How many times it was saved in Sprocket, from 1 */
  version: number
  description: string
  offerInTracket: boolean
  offerForPullRequests: boolean
  forRequests: boolean
  maxParallelRuns: number
  board: boolean
  layout: Record<string, Point>
  colleagues: Colleagues
  teamLimits: TeamLimits
  triggers: Trigger[]
  file: string
  agents: AgentType[]
  steps: WorkflowStep[]
}

/** A workflow file that couldn't be read, with why. */
export interface WorkflowProblem {
  file: string
  message: string
}

export interface WorkflowList {
  workflows: Workflow[]
  problems: WorkflowProblem[]
}

export type RunState = 'running' | 'waiting' | 'passed' | 'failed' | 'cancelled' | 'interrupted'
/** `preparing` and `queued`: a launch step making its ticket's worktree, or waiting for its workflow to have room */
export type JobState = 'running' | 'waiting' | 'done' | 'failed' | 'rejected' | 'stopped' | 'interrupted' | 'preparing' | 'queued'

export interface Ticket {
  key: string
  title: string
  url: string
}

/** One problem a reviewing step reported (`findings: true`) */
export interface Finding {
  id: number
  severity: 'high' | 'medium' | 'low'
  title: string
  /** A path in the run's folder; none for the change as a whole */
  file: string | null
  line: number | null
  endLine: number | null
  body: string
  suggestion: string | null
  /** The agent types that found it, first finder first */
  foundBy: string[]
  jobIds: string[]
  headSha: string | null
  at: string
}

/** A pull request a run works on, instead of a ticket (started by LeafDiff): on github.com, a GitHub Enterprise host, or
 * a GitLab (a merge request) */
export interface PullRequest {
  /** `owner/name`, or `group/sub/project` on GitLab */
  repo: string
  number: number
  title: string
  url: string
  /** The commit its checkout is at */
  headSha: string
  /** The branch it merges into */
  baseRef: string
  /** Its host when not github.com (`git.acme.net`, `gitlab.acme.net:8443`) */
  host?: string
  /** GitHub when not given */
  kind?: 'github' | 'gitlab'
}

/** `#412` on GitHub, `!57` on GitLab, as each host writes them */
export function prNumber(pr: Pick<PullRequest, 'number' | 'kind'>): string {
  return `${pr.kind === 'gitlab' ? '!' : '#'}${pr.number}`
}

/** Where a pull request lives, in a few words */
export function prHostName(pr: Pick<PullRequest, 'host' | 'kind'>): string {
  return pr.kind === 'gitlab' ? 'GitLab' : pr.host ? 'GitHub Enterprise' : 'GitHub'
}

export interface Job {
  id: string
  stepId: string
  /** `ask`: another agent type answering a question a step asked (its `parentJob`) */
  kind: 'agent' | 'approval' | 'action' | 'condition' | 'loop' | 'ask' | 'team' | 'member' | 'launch' | 'switch' | 'script' | 'chat'
  /** `""` in the workflow itself; `each[2]/` for the third item of the loop `each` */
  scope: string
  /** Redone since (after a rejection or a retry): history only */
  superseded: boolean
  /** A JSON output; a loop's items */
  data: unknown
  /** For an ask: the job that asked, and its question */
  parentJob: string | null
  question: string | null
  /** For a launch step: the run it started */
  launchedRun: string | null
  state: JobState
  attempt: number
  output: string | null
  error: string | null
  costUsd: number | null
  startedAt: string | null
  endedAt: string | null
  hasSession: boolean
  /** Oldest first: started, tool asks and answers, done or failed */
  log: LogLine[]
}

export interface LogLine {
  at: string
  what: string
  detail: string | null
}

export interface ActivityItem extends LogLine {
  runId: string | null
  ticketKey: string | null
  workflowName: string | null
  number: number | null
}

export interface McpServers {
  /** When the agent session they were read from started; null until an agent has run */
  seenAt: string | null
  servers: { name: string; status: string; source: string | null }[]
}

export interface ApiCall {
  /** Milliseconds since 1970 */
  at: number
  method: string
  path: string
  status: number
}

export interface Approval {
  id: string
  /** `gate`: an approval step. `tool`: an agent asking before a tool call */
  kind: 'gate' | 'tool'
  jobId: string | null
  summary: string
  toolName: string | null
  input: unknown
  createdAt: string
}

export interface Run {
  id: string
  workflowId: string
  workflowName: string
  number: number
  ticket: Ticket | null
  pullRequest: PullRequest | null
  folder: string
  startedBy: string
  /** What someone asked for, on a run started from a request */
  request: string | null
  /** For a run launched by another run's step: that run */
  parentRun: string | null
  state: RunState
  startedAt: string
  endedAt: string | null
  steps: WorkflowStep[]
  /** Whether its workflow has a board */
  board: boolean
  /** The board, oldest first */
  notes: Note[]
  /** What its reviewing steps reported, the same reports merged: in one run's view, empty in lists of runs */
  findings: Finding[]
  /** How many findings it has, in every view */
  findingCount: number
  jobs: Job[]
  /** Pending only */
  approvals: Approval[]
  costUsd: number
}

export type SignalKind = 'rejection' | 'toolDenied' | 'failure' | 'findings' | 'note'

/** Something that went wrong for a shared agent type in one of its latest runs. */
export interface Signal {
  /** `gate:<approval>`, `tool:<approval>`, `job:<job>`, `review:<job>` or `note:<note>` */
  id: string
  kind: SignalKind
  at: string
  runId: string
  runNumber: number
  workflowName: string
  /** null: a run on a folder, with no Jira ticket */
  ticketKey: string | null
  folder: string
  /** The step of the agent type it concerns; null for a note to the agent type */
  step: string | null
  /** What was said, or what went wrong */
  text: string
  /** What it was about: the start of the rejected summary, the tool and its input, the review that found it */
  context: string | null
}

export interface ProposalEdit {
  /** Text of the instructions to replace, found once; empty adds `replace` at the end */
  find: string
  replace: string
  /** Ids of the signals it rests on */
  signals: string[]
}

/** What a review answered */
export interface ProposalAnswer {
  title: string
  rationale: string
  edits: ProposalEdit[]
  description: string | null
  /** Lessons that belong somewhere else than this agent type's instructions */
  elsewhere: { where: string; lesson: string; signals: string[] }[]
}

export interface DiffLine {
  kind: 'same' | 'add' | 'remove'
  text: string
}

/** What a proposal would make of the agent type, as the core worked it out */
export interface ProposalChange {
  instructions: string
  /** null: the description stays as it is */
  description: string | null
  diff: DiffLine[]
  /** What to notice before applying: "Removes a rule" */
  flags: string[]
}

/**
 * `reviewing`; then `pending` (waiting for you), `empty` (the review proposed nothing), `refused` (its answer
 * didn't pass the checks) or `failed`; then `applied`, `rejected` or `dismissed`.
 */
export type ProposalState = 'reviewing' | 'pending' | 'empty' | 'refused' | 'failed' | 'applied' | 'rejected' | 'dismissed'

/** A review of a shared agent type and what came of it. */
export interface Proposal {
  id: string
  agent: string
  state: ProposalState
  model: string
  answer: ProposalAnswer | null
  change: ProposalChange | null
  /** Pending, and the agent type changed since the review read it: it can't be applied any more */
  stale: boolean
  /** The signals the review read */
  signals: Signal[]
  /** Why it failed or was refused */
  problem: string | null
  /** Your note, on a rejected one */
  note: string | null
  costUsd: number | null
  createdAt: string
  endedAt: string | null
  decidedBy: string | null
  decidedAt: string | null
}

/** What went wrong for an agent type in a set of its runs, by the same rules as its signals. */
export interface RunCounts {
  runs: number
  /** Gates rejected, for a step of this agent type */
  rejected: number
  /** Reviews that found blocking problems in its work */
  blocking: number
  /** Its jobs that failed */
  failed: number
}

/** A proposal applied to an agent type, and how its runs went before and after. */
export interface AppliedChange {
  id: string
  title: string
  decidedBy: string | null
  decidedAt: string
  /** What it changed in the instructions, as applied */
  diff: DiffLine[]
  restoredBy: string | null
  restoredAt: string | null
  /** The latest change still applied: the one Restore puts back */
  restorable: boolean
  /**
   * The runs after it, until it was restored (20 at most), and as many runs just before it. `since`: how many
   * runs came after it, whether or not as many came before
   */
  counts: { since: number; before: RunCounts; after: RunCounts }
}

/** A note on a run's board, by one of its agents or by a person. */
export interface Note {
  id: number
  at: string
  /** The step that posted it (`fix (each 2)`), or the person */
  author: string
  /** The agent type; null for a person */
  agent: string | null
  jobId: string | null
  /** A step or an agent type it is for; everyone when null */
  to: string | null
  body: string
}

export interface StartRunRequest {
  workflow: string
  ticket: Ticket | null
  pullRequest?: PullRequest | null
  folder: string
  startedBy: string
  /** What you want done, for a workflow that runs requests */
  request?: string
}

export const inTauri = '__TAURI_INTERNALS__' in window

async function call<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!inTauri) throw { kind: 'notInApp', message: 'Open this in the Sprocket app' } satisfies AppError
  return invoke<T>(command, args)
}

export const api = {
  status: () => call<AppStatus>('app_status'),
  workflows: () => call<WorkflowList>('list_workflows'),
  /** The bearer token Tracket needs, from the keychain */
  apiToken: () => call<string>('api_token'),
  openDataDir: () => call<void>('open_data_dir'),
  /** The latest `limit` runs (100 when left out), and every run still going however old */
  runs: (ticket?: string, limit?: number) => call<Run[]>('list_runs', { ticket: ticket ?? null, limit: limit ?? null }),
  runFindings: (runId: string) => call<Finding[]>('run_findings', { runId }),
  startRun: (request: StartRunRequest) => call<Run>('start_run', { request }),
  decide: (id: string, approve: boolean, reason?: string) =>
    call<void>('decide_approval', { id, approve, reason: reason || null }),
  cancelRun: (id: string) => call<void>('cancel_run', { id }),
  postNote: (runId: string, body: string, to: string | null) => call<Note>('post_note', { runId, body, to }),
  retryJob: (id: string) => call<void>('retry_job', { id }),
  /** Stops one agent while it works: its job is interrupted, and Retry resumes it */
  stopJob: (id: string) => call<void>('stop_job', { id }),
  settings: () => call<CoreSettings>('get_settings'),
  setSettings: (settings: CoreSettings) => call<CoreSettings>('set_settings', { settings }),
  /** Whether Windows starts Sprocket when you sign in */
  autostart: () => call<boolean>('get_autostart'),
  setAutostart: (on: boolean) => call<boolean>('set_autostart', { on }),
  /** Turns one of a workflow's triggers (its place in `triggers`) on or off */
  setTriggerOn: (workflow: string, index: number, on: boolean) => call<Workflow>('set_trigger_on', { workflow, index, on }),
  /** To a step's agent: read at its next turn while it works, or a chat on its session once it's over */
  sayToJob: (id: string, text: string) => call<void>('say_to_job', { id, text }),
  /** The agent session's messages, as the Agent SDK sent them */
  jobMessages: (id: string) => call<unknown[]>('job_messages', { id }),
  activity: (limit = 30) => call<ActivityItem[]>('activity', { limit }),
  mcpServers: () => call<McpServers>('mcp_servers'),
  apiCalls: () => call<ApiCall[]>('api_calls'),
  agents: () => call<AgentList>('list_agents'),
  /** What went wrong for each shared agent type in its latest runs, by agent type, newest first */
  agentSignals: () => call<Record<string, Signal[]>>('agent_signals'),
  /** Starts a review of a shared agent type: one model call, whose answer comes later as a proposal */
  reviewAgent: (id: string) => call<Proposal>('review_agent', { id }),
  /** The latest reviews and what came of them, newest first */
  proposals: (agent?: string) => call<Proposal[]>('agent_proposals', { agent: agent ?? null }),
  /** Applies a pending proposal, as proposed or with the instructions you wrote instead */
  applyProposal: (id: string, edited?: { instructions: string; description: string | null }) =>
    call<Proposal>('apply_proposal', { id, edited: edited ?? null }),
  /** Rejects a pending proposal; the next review of the agent type reads the note */
  rejectProposal: (id: string, note: string) => call<Proposal>('reject_proposal', { id, note }),
  /** Closes a proposal with no note; the signals it read don't come back */
  dismissProposal: (id: string) => call<Proposal>('dismiss_proposal', { id }),
  /**
   * Puts back the instructions and description from before the latest applied proposal. Fails with kind `changed`
   * when the agent type was edited since, unless `force`: ask first.
   */
  restoreProposal: (id: string, force: boolean) => call<null>('restore_proposal', { id, force }),
  /** The proposals applied to an agent type, newest first, with the counts of its runs before and after each */
  agentChanges: (agent: string) => call<AppliedChange[]>('agent_changes', { agent }),
  saveWorkflow: (id: string, draft: WorkflowDraft) => call<Workflow>('save_workflow', { id, draft }),
  createWorkflow: (name: string) => call<Workflow>('create_workflow', { name }),
  deleteWorkflow: (id: string) => call<void>('delete_workflow', { id }),
  saveAgent: (id: string, draft: AgentDraft, create: boolean) => call<AgentType>('save_agent', { id, draft, create }),
  deleteAgent: (id: string) => call<void>('delete_agent', { id }),
  /** Moves an agent type defined in a workflow file to the shared ones */
  shareAgent: (workflow: string, id: string) => call<AgentType>('share_agent', { workflow, id }),
  /** A workflow's YAML file, in the default editor */
  openWorkflowFile: (file: string) => call<void>('open_workflow_file', { file }),
  /** Starts a workflow on a repository, with no ticket */
  runNow: (workflow: string, folder: string, request: string | null) => call<Run>('run_now', { workflow, folder, request }),
  triggerStatuses: (workflow: string) => call<TriggerStatus[]>('trigger_statuses', { workflow }),
  /** The next three times a cron expression gives, or why it can't be read */
  schedulePreview: (expression: string) => call<string[]>('schedule_preview', { expression }),
}
