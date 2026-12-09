/** Activity rows (`run.started`, `tool.asked`…) in words, for the event feed and the job logs. */
export function describe(what: string, detail: string | null): string {
  const d = detail ?? ''
  switch (what) {
    case 'run.started':
      return `Run started: ${d}`
    case 'run.passed':
      return 'Run passed'
    case 'run.cancelled':
      return `Run cancelled by ${d}`
    case 'run.interrupted':
      return `Run interrupted: ${d}`
    case 'job.started':
      return `Step ${d} started`
    case 'job.resumed':
      return `Step ${d} resumed its session`
    case 'launch.started':
      return `Launched ${d}`
    case 'trigger.started':
      return `Started after it: ${d}`
    case 'trigger.skipped':
      return `Not started after it: ${d}`
    case 'launch.preparing':
      return `Making the worktree for ${d}`
    case 'launch.queued':
      return `Waiting for room: ${d}`
    case 'job.retried':
      return `Step ${d} retried`
    case 'script.ended':
      return `Script ${d}`
    case 'job.done':
      return `Step ${d} done`
    case 'job.failed':
      return `Step failed: ${d}`
    case 'job.interrupted':
      return `Interrupted: ${d}`
    case 'gate.opened':
      return `Waiting for approval at ${d}`
    case 'gate.approved':
      return `Approved by ${d}`
    case 'gate.rejected':
      return `Rejected by ${d}`
    case 'tool.asked':
      return `Agent asks to use ${d}`
    case 'tool.approved':
      return `Tool allowed by ${d}`
    case 'tool.rejected':
      return `Tool denied by ${d}`
    case 'note.posted':
      return `Note on the board from ${d}`
    case 'team.started':
      return `Team at work: ${d}`
    case 'team.finished':
      return `Team done: ${d}`
    case 'team.limit':
      return `Team stopped at a limit: ${d}`
    case 'team.resumed':
      return `Team goes on: ${d}`
    case 'talk.said':
      return `You: ${d}`
    case 'talk.answered':
      return 'The agent answered you'
    case 'talk.failed':
      return `Couldn't talk to the agent: ${d}`
    case 'colleague.asked':
      return `Asked ${d}`
    case 'colleague.answered':
      return `${d} answered`
    case 'colleague.failed':
      return `${d} couldn't answer`
    case 'question.asked':
      return `Question: ${d}`
    case 'question.followed_up':
      return `Follow-up question to ${d}`
    case 'question.stopped':
      return `Question stopped ${d}`
    default:
      return d ? `${what}: ${d}` : what
  }
}

/** Events that need someone's attention are shown in the waiting colour. */
export function isAttention(what: string) {
  return what === 'gate.opened' || what === 'tool.asked' || what.endsWith('.failed') || what.endsWith('.interrupted')
}
