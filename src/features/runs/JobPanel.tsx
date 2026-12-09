import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { ChevronRight } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Dialog } from '@/components/Dialog'
import { KindIcon } from '@/components/FlowGraph'
import { KINDS } from '@/lib/flow'
import { ApprovalCard } from '@/features/approvals/ApprovalCard'
import { describe } from '@/lib/activity'
import { api, prNumber, type AppError, type Finding, type Job, type Run } from '@/lib/api'
import { duration, startedFrom, usd, when } from '@/lib/format'
import { findPlace, scopeLabel } from '@/lib/steps'
import { cn } from '@/lib/utils'
import { StateDot, stateLabel } from './StateBadge'
import { Transcript } from './Transcript'
import { useRunSelection } from './useRunSelection'

function Facts({ rows }: { rows: [string, ReactNode, boolean?][] }) {
  return (
    <dl className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-2 text-[13px]">
      {rows.map(([label, value, strong]) => (
        <div key={label} className="contents">
          <dt className="text-ct-text-3">{label}</dt>
          <dd className={strong ? 'min-w-0 font-semibold' : 'min-w-0'}>{value}</dd>
        </div>
      ))}
    </dl>
  )
}

function Heading({ mark, eyebrow, title }: { mark: ReactNode; eyebrow: string; title: string }) {
  return (
    <div className="flex items-center gap-2.5">
      {mark}
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="ct-eyebrow">{eyebrow}</span>
        <span className="truncate text-base font-bold">{title}</span>
      </span>
    </div>
  )
}

/** Colour of a log line, as in the mockup's dark log. */
function logColor(what: string) {
  if (what === 'job.done' || what.endsWith('.approved') || what === 'run.passed') return 'var(--ct-log-ok)'
  if (what.endsWith('.failed') || what.endsWith('.rejected') || what.endsWith('.interrupted')) return 'var(--ct-log-err)'
  if (what === 'gate.opened' || what === 'tool.asked') return 'var(--ct-log-wait)'
  return 'var(--ct-log)'
}

/** The trigger and the end node: what started the run, and how it ended. */
export function RunEndsPanel({ run, which }: { run: Run; which: 'trigger' | 'end' }) {
  return which === 'trigger' ? (
    <div className="flex flex-col gap-[18px]">
      <Heading mark={<KindIcon kind="trigger" size={28} />} eyebrow="Trigger" title={startedFrom(run)} />
      <Facts
        rows={[
          ['Started by', run.startedBy],
          ['Started', when(run.startedAt)],
          run.pullRequest
            ? [run.pullRequest.kind === 'gitlab' ? 'Merge request' : 'Pull request', `${run.pullRequest.repo}${prNumber(run.pullRequest)} ${run.pullRequest.title}`]
            : ['Ticket', run.ticket ? `${run.ticket.key} ${run.ticket.title}` : 'None: it works on the folder'],
          [run.ticket ? 'Worktree' : run.pullRequest ? 'Checkout' : 'Folder', <span key="v" className="text-xs break-all ct-mono">{run.folder}</span>],
        ]}
      />
    </div>
  ) : (
    <div className="flex flex-col gap-[18px]">
      <Heading mark={<KindIcon kind="end" size={28} />} eyebrow="End" title="How the run ends" />
      <Facts rows={[['Status', stateLabel(run.state), true], ['Ended', run.endedAt ? when(run.endedAt) : 'Not yet'], ['Cost', usd(run.costUsd) || '–']]} />
    </div>
  )
}

/** A team step's members: the latest session of each, its state and what it ended with. */
function Members({ run, team }: { run: Run; team: Job }) {
  const [open, setOpen] = useState<string | null>(null)
  const all = run.jobs.filter((j) => j.kind === 'member' && j.parentJob === team.id)
  const latest = [...new Map(all.map((j) => [j.stepId, j])).values()]
  const shown = latest.find((m) => m.id === open)
  return (
    <div className="flex flex-col gap-2">
      <span className="text-[13px] font-semibold">Members</span>
      <ul className="flex flex-col gap-1.5">
        {latest.map((m) => (
          <li key={m.id} className="flex flex-col gap-1 rounded-lg border border-ct-border p-2.5 text-[13px]">
            <span className="flex items-center gap-2">
              <StateDot state={m.state} size={10} />
              <strong className="font-semibold">{m.stepId.split('~')[1]}</strong>
              <span className="text-xs text-ct-text-3">
                {stateLabel(m.state)}
                {m.attempt > 1 ? ` · session ${m.attempt}` : ''}
              </span>
              <button type="button" className="ml-auto text-xs underline underline-offset-2" onClick={() => setOpen(m.id)}>
                Session
              </button>
            </span>
            {m.error && <p className="text-xs" style={{ color: 'var(--ct-pill-fail)' }}>{m.error}</p>}
          </li>
        ))}
      </ul>
      <p className="text-xs text-ct-text-3">They talk on the board: open it with Board, above.</p>
      {shown && (
        <Dialog title={`${shown.stepId.split('~')[1]} · ${team.stepId}`} onClose={() => setOpen(null)}>
          <Transcript jobId={shown.id} live={shown.state === 'running' || shown.state === 'waiting'} />
        </Dialog>
      )}
    </div>
  )
}

/** What a job asked other agent types: the question, who, and the answer (or how far it got). */
function Asks({ run, parent }: { run: Run; parent: Job }) {
  const [open, setOpen] = useState<string | null>(null)
  const asks = run.jobs.filter((j) => j.kind === 'ask' && j.parentJob === parent.id)
  if (!asks.length) return null
  const shown = asks.find((a) => a.id === open)
  return (
    <div className="flex flex-col gap-2">
      <span className="text-[13px] font-semibold">Asked colleagues</span>
      <ol className="flex flex-col gap-2">
        {asks.map((a) => (
          <li key={a.id} className="flex flex-col gap-1.5 rounded-lg border border-ct-border p-2.5 text-[13px]">
            <span className="flex items-center gap-2">
              <StateDot state={a.state} size={10} />
              <strong className="font-semibold">{a.stepId.split('~')[1]}</strong>
              <span className="text-xs text-ct-text-3">{stateLabel(a.state)}</span>
              <button type="button" className="ml-auto text-xs underline underline-offset-2" onClick={() => setOpen(a.id)}>
                Session
              </button>
            </span>
            <p className="text-ct-text-2">{a.question}</p>
            {a.output && <pre className="max-h-40 overflow-auto rounded-md bg-ct-subtle p-2 text-xs whitespace-pre-wrap ct-mono">{a.output}</pre>}
            {a.error && <p className="text-xs" style={{ color: 'var(--ct-pill-fail)' }}>{a.error}</p>}
          </li>
        ))}
      </ol>
      {shown && (
        <Dialog title={`${shown.stepId.split('~')[1]} · asked by ${parent.stepId}`} onClose={() => setOpen(null)}>
          <Transcript jobId={shown.id} live={shown.state === 'running' || shown.state === 'waiting'} />
        </Dialog>
      )}
    </div>
  )
}

/**
 * Talking with the step's agent. While it works, a message reaches it at its next turn (it shows in its session).
 * Once it's over, a message resumes its session as a chat: the run doesn't wait for it.
 */
/** What a script step gave: its exit code, then what it printed */
function ScriptResult({ data }: { data: { exit_code: number; stdout: string; stderr: string } }) {
  const pre = 'max-h-60 overflow-auto rounded-lg border border-ct-border bg-ct-subtle p-3 text-xs whitespace-pre-wrap ct-mono'
  return (
    <div className="flex flex-col gap-2">
      <p className="text-[13px]">
        Exit code <strong className="ct-mono">{data.exit_code}</strong>
        <span className="ml-2 text-xs text-ct-text-3">{data.exit_code === 0 ? 'succeeded' : 'non-zero: the steps after it decide what that means'}</span>
      </p>
      <Fold title="Output (stdout)">
        <pre className={pre}>{data.stdout || '(nothing)'}</pre>
      </Fold>
      {data.stderr && (
        <Fold title="Errors (stderr)">
          <pre className={pre}>{data.stderr}</pre>
        </Fold>
      )}
    </div>
  )
}

/** Stops this agent (or script) while it works; the rest of the run goes on, and Retry resumes it */
export function StopAgent({ job, small }: { job: Job; small?: boolean }) {
  const queryClient = useQueryClient()
  const stop = useMutation({
    mutationFn: () => api.stopJob(job.id),
    onSettled: () => queryClient.invalidateQueries({ queryKey: ['runs'] }),
  })
  if (job.state !== 'running' && job.state !== 'waiting') return null
  const script = job.kind === 'script'
  return (
    <>
      <button
        type="button"
        className={cn('ct-btn ct-btn-danger', small && 'ct-btn-sm')}
        disabled={stop.isPending}
        title={
          script
            ? 'Stops this script and what it started. The step shows as interrupted, and Retry runs it again.'
            : 'Stops this agent only. The step shows as interrupted, and Resume picks its session up again.'
        }
        onClick={() => stop.mutate()}
      >
        {script ? 'Stop script' : 'Stop agent'}
      </button>
      {stop.error && <p className="text-xs text-ct-failed">{(stop.error as unknown as AppError).message}</p>}
    </>
  )
}

export function Talk({ run, job, bare }: { run: Run; job: Job; bare?: boolean }) {
  const queryClient = useQueryClient()
  const [text, setText] = useState('')
  const [open, setOpen] = useState<string | null>(null)
  const working = job.state === 'running' || job.state === 'waiting'
  const chats = run.jobs.filter((j) => j.kind === 'chat' && j.parentJob === job.id)
  const chatting = chats.some((c) => c.state === 'running' || c.state === 'waiting')
  const send = useMutation({
    mutationFn: () => api.sayToJob(job.id, text),
    onSuccess: () => {
      setText('')
      void queryClient.invalidateQueries({ queryKey: ['job-messages', job.id] })
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: ['runs'] }),
  })
  if (!working && !job.hasSession) return null
  const shown = chats.find((c) => c.id === open)
  return (
    <div className="flex flex-col gap-2">
      {!bare && <span className="text-[13px] font-semibold">Talk with the agent</span>}
      {!bare && chats.length > 0 && (
        <ol className="flex flex-col gap-2">
          {chats.map((c) => (
            <li key={c.id} className="flex flex-col gap-1.5 rounded-lg border border-ct-border p-2.5 text-[13px]">
              <span className="flex items-center gap-2">
                <StateDot state={c.state} size={10} />
                <span className="min-w-0 flex-1 truncate">
                  <span className="mr-1.5 text-xs font-semibold text-ct-text-3">You</span>
                  {c.question}
                </span>
                <button type="button" className="text-xs underline underline-offset-2" onClick={() => setOpen(c.id)}>
                  Session
                </button>
              </span>
              {c.output && <p className="whitespace-pre-wrap text-ct-text-2">{c.output}</p>}
              {!c.output && (c.state === 'running' || c.state === 'waiting') && <p className="text-xs text-ct-text-3">Answering…</p>}
              {c.error && <p className="text-xs" style={{ color: 'var(--ct-pill-fail)' }}>{c.error}</p>}
            </li>
          ))}
        </ol>
      )}
      <form
        className="flex flex-col gap-2"
        onSubmit={(e) => {
          e.preventDefault()
          if (text.trim()) send.mutate()
        }}
      >
        <textarea
          className="ct-input min-h-16 resize-y py-2.5 leading-normal"
          aria-label="Message to the agent"
          placeholder={working ? 'Tell it something while it works…' : 'Ask about what it did, or ask for a change…'}
          value={text}
          onChange={(e) => setText(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter' && (e.ctrlKey || e.metaKey) && text.trim()) {
              e.preventDefault()
              send.mutate()
            }
          }}
        />
        <span className="flex items-center gap-2">
          <span className="flex-1 text-xs text-[var(--mfg)]">
            {working
              ? 'It reads this at its next turn: open its session to follow.'
              : chatting
                ? 'It reads this once it has answered.'
                : 'Its session picks up again to answer you. The run doesn’t wait.'}
          </span>
          {bare && (job.kind === 'agent' || job.kind === 'action') && <StopAgent job={job} small />}
          <button type="submit" className="ct-btn ct-btn-sm ct-btn-primary" disabled={!text.trim() || send.isPending}>
            Send <kbd className="ml-1 text-[11px] opacity-60">Ctrl ↵</kbd>
          </button>
        </span>
        {send.error && <p className="text-xs text-ct-failed">{(send.error as unknown as AppError).message}</p>}
      </form>
      {shown && (
        <Dialog title={`Talk · ${job.stepId}`} onClose={() => setOpen(null)}>
          <Transcript jobId={shown.id} live={shown.state === 'running' || shown.state === 'waiting'} />
        </Dialog>
      )}
    </div>
  )
}

/** A section that folds: its title is the button; open or closed to start with */
function Fold({ title, open: initial = true, children }: { title: ReactNode; open?: boolean; children: ReactNode }) {
  const [open, setOpen] = useState(initial)
  return (
    <div className="flex flex-col gap-2">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="-mx-1 flex items-center gap-1.5 rounded-lg px-1 py-0.5 text-left text-[13px] font-semibold hover:bg-[var(--hover)]">
        <ChevronRight className={cn('size-3.5 flex-none text-[var(--mfg)] transition-transform', open && 'rotate-90')} aria-hidden />
        {title}
      </button>
      {open && children}
    </div>
  )
}

/** What you asked an agent after its step, and its answers, as a conversation */
export function Chats({ run, job }: { run: Run; job: Job }) {
  const chats = run.jobs.filter((j) => j.kind === 'chat' && j.parentJob === job.id)
  return (
    <>
      {chats.map((c) => (
        <div key={c.id} className="flex flex-col gap-2.5 text-[13px] leading-normal">
          <p className="max-w-[86%] self-end rounded-[14px] bg-[var(--btn)] px-3.5 py-2.5 whitespace-pre-wrap text-[var(--btn-fg)]">{c.question}</p>
          {c.output && <p className="max-w-[86%] self-start rounded-[14px] bg-[var(--raise)] px-3.5 py-2.5 whitespace-pre-wrap">{c.output}</p>}
          {!c.output && (c.state === 'running' || c.state === 'waiting') && <p className="self-start text-xs text-[var(--mfg)]">Answering…</p>}
          {c.error && <p className="self-start text-xs text-[var(--t-f)]">{c.error}</p>}
        </div>
      ))}
    </>
  )
}

const SEVERITY: Record<Finding['severity'], string> = { high: 'High', medium: 'Medium', low: 'Low' }

/** What a reviewing step reported: severity, title, where, and the finders when there are several. */
function Findings({ run, jobId }: { run: Run; jobId: string }) {
  // Lists of runs carry only the count: fetched again when it changes
  const { data } = useQuery({
    queryKey: ['findings', run.id, run.findingCount],
    queryFn: () => api.runFindings(run.id),
    enabled: run.findingCount > 0,
  })
  const findings = (data ?? []).filter((f) => f.jobIds.includes(jobId))
  if (!findings.length) return null
  return (
    <Fold title={`Findings · ${findings.length}`}>
      <ol className="flex flex-col gap-2">
        {findings.map((f) => (
          <li key={f.id} className="flex flex-col gap-1 rounded-lg border border-ct-border p-3 text-[13px]">
            <span className="flex flex-wrap items-baseline gap-2">
              <span className="text-xs font-semibold uppercase">{SEVERITY[f.severity]}</span>
              <span className="font-semibold">{f.title}</span>
            </span>
            {f.file && (
              <span className="text-xs text-ct-text-2 ct-mono">
                {f.file}
                {f.line ? `:${f.line}${f.endLine && f.endLine !== f.line ? `-${f.endLine}` : ''}` : ''}
              </span>
            )}
            <span className="whitespace-pre-wrap">{f.body}</span>
            {f.suggestion && <pre className="max-h-40 overflow-auto rounded-md bg-ct-subtle p-2 text-xs whitespace-pre-wrap ct-mono">{f.suggestion}</pre>}
            {f.foundBy.length > 1 && <span className="text-xs text-ct-text-3">Found by {f.foundBy.join(' and ')}</span>}
          </li>
        ))}
      </ol>
    </Fold>
  )
}

/** The selected step: its job (in a loop, one per item; an earlier attempt), what it waits for, its log and session. */
export function JobPanel({ run, stepId, onOpenSession }: { run: Run; stepId: string; onOpenSession?: (jobId: string) => void }) {
  const queryClient = useQueryClient()
  const place = findPlace(run.steps, stepId)
  const step = place?.step
  const jobs = run.jobs.filter((j) => j.stepId === stepId)
  // A step in a loop runs once per item: its jobs by item, the busy or latest one shown first
  const scopes = [...new Set(jobs.map((j) => j.scope))]
  const busy = jobs.find((j) => !j.superseded && (j.state === 'waiting' || j.state === 'running'))
  const [scopeId, setScope] = useState<string | null>(null)
  const scope = scopeId !== null && scopes.includes(scopeId) ? scopeId : (busy?.scope ?? jobs.at(-1)?.scope ?? '')
  const attempts = jobs.filter((j) => j.scope === scope)
  const [attemptId, setAttemptId] = useState<string | null>(null)
  const [sessionOpen, setSessionOpen] = useState(false)
  const job: Job | undefined = attempts.find((j) => j.id === attemptId) ?? attempts.at(-1)
  const retry = useMutation({
    mutationFn: () => api.retryJob(job!.id),
    onSettled: () => queryClient.invalidateQueries({ queryKey: ['runs'] }),
  })
  if (!step || !place) return null

  const runsAgent = step.kind === 'agent' || step.kind === 'action'
  // Its own, and its colleagues' (an asked agent wanting to use a tool)
  const approvals = run.approvals.filter((a) => a.jobId === job?.id || run.jobs.some((j) => j.id === a.jobId && j.parentJob === job?.id))
  const canRetry =
    !!job &&
    !job.superseded &&
    job === attempts.at(-1) &&
    (job.state === 'failed' || job.state === 'interrupted' || job.state === 'rejected') &&
    (run.state === 'failed' || run.state === 'interrupted')
  const where = place.parent
    ? `in ${place.parent.id}${place.branch === 'then' ? ' · yes' : place.branch === 'else' ? ' · no' : ''}`
    : `step ${place.index + 1}`
  const items = step.kind === 'forEach' && job && Array.isArray(job.data) ? (job.data as unknown[]) : null
  const itemState = (i: number) => {
    const prefix = `${job!.scope}${step.id}[${i}]/`
    const inItem = run.jobs.filter((j) => !j.superseded && j.scope.startsWith(prefix))
    return (
      inItem.find((j) => j.state === 'waiting' || j.state === 'running')?.state ??
      inItem.find((j) => j.state !== 'done')?.state ??
      inItem.at(-1)?.state ??
      'pending'
    )
  }

  return (
    <div className="flex min-h-full flex-col gap-[18px]">
      <Heading mark={<StateDot state={job?.state ?? 'pending'} size={28} />} eyebrow={`${KINDS[step.kind].label} · ${where}`} title={step.id} />

      {scopes.length > 1 && (
        <div className="flex flex-wrap gap-1.5" role="group" aria-label="Items">
          {scopes.map((sc) => {
            const latest = jobs.filter((j) => j.scope === sc).at(-1)
            return (
              <button
                key={sc}
                type="button"
                className="ct-chip flex items-center gap-1.5"
                aria-pressed={sc === scope}
                onClick={() => {
                  setScope(sc)
                  setAttemptId(null)
                }}
              >
                <StateDot state={latest?.state ?? 'pending'} size={8} />
                {scopeLabel(sc)}
              </button>
            )
          })}
        </div>
      )}

      {!job ? (
        <p className="text-ct-text-3">Not started yet.</p>
      ) : (
        <>
          <Facts
            rows={[
              ['Status', `${stateLabel(job.state)}${job.superseded ? ' (redone since)' : ''}`, true],
              ...(scope ? ([['Item', scopeLabel(scope)]] as [string, string][]) : []),
              ['Run by', runsAgent ? step.agent : step.kind === 'approval' ? 'You' : step.kind === 'team' ? (step.team?.members.join(', ') ?? 'the team') : 'Sprocket'],
              ['Duration', duration(job.startedAt, job.endedAt) || '–'],
              ['Attempt', `${job.attempt} of ${attempts.length}`],
              ...(job.costUsd ? ([['Cost', usd(job.costUsd)]] as [string, string][]) : []),
            ]}
          />
          {attempts.length > 1 && (
            <div className="flex flex-wrap gap-1.5" role="group" aria-label="Attempts">
              {attempts.map((a) => (
                <button key={a.id} type="button" className="ct-chip flex items-center gap-1.5" aria-pressed={a.id === job.id} onClick={() => setAttemptId(a.id)}>
                  <StateDot state={a.state} size={8} />
                  Attempt {a.attempt}
                </button>
              ))}
            </div>
          )}

          <Asks run={run} parent={job} />
          {job.kind === 'team' && <Members run={run} team={job} />}
          {job.kind === 'launch' && job.launchedRun && (
            <button type="button" className="ct-btn self-start" onClick={() => useRunSelection.getState().select(job.launchedRun)}>
              Open the run it launched
            </button>
          )}

          {approvals.map((a) => (
            <ApprovalCard key={a.id} approval={a} run={run} />
          ))}
          {job.error && (
            <p className="rounded-lg p-2.5 text-[13px]" style={{ background: 'var(--ct-pill-fail-bg)', color: 'var(--ct-pill-fail)' }}>
              {job.error}
            </p>
          )}

          {step.kind === 'condition' && (
            <div className="flex flex-col gap-2">
              <span className="text-[13px] font-semibold">Took</span>
              <p>
                <strong>{job.output === 'then' ? 'yes' : job.output === 'else' ? 'no' : '–'}</strong>
                <code className="ml-2 text-xs text-ct-text-3 ct-mono">{step.if}</code>
              </p>
            </div>
          )}

          {items && (
            <div className="flex flex-col gap-2">
              <span className="text-[13px] font-semibold">Items</span>
              <ol className="flex flex-col gap-1">
                {items.map((item, i) => (
                  <li key={i} className="flex items-center gap-2 rounded-lg border border-ct-border px-2.5 py-1.5 text-[13px]">
                    <StateDot state={itemState(i)} size={10} />
                    <span className="text-ct-text-3">{i + 1}</span>
                    <span className="truncate text-xs ct-mono">{typeof item === 'string' ? item : JSON.stringify(item)}</span>
                  </li>
                ))}
              </ol>
            </div>
          )}

          <Findings run={run} jobId={job.id} />

          {job.kind === 'script' && job.data != null ? (
            <ScriptResult data={job.data as { exit_code: number; stdout: string; stderr: string }} />
          ) : job.data != null && step.kind !== 'forEach' ? (
            <Fold title="JSON output">
              <pre className="max-h-60 overflow-auto rounded-lg border border-ct-border bg-ct-subtle p-3 text-xs whitespace-pre-wrap ct-mono">{JSON.stringify(job.data, null, 2)}</pre>
            </Fold>
          ) : (
            job.output &&
            step.kind !== 'condition' && (
              <Fold title={step.kind === 'approval' ? 'Note' : step.kind === 'forEach' ? 'Results' : 'Output'}>
                <pre className="max-h-60 overflow-auto rounded-lg border border-ct-border bg-ct-subtle p-3 text-xs whitespace-pre-wrap ct-mono">{job.output}</pre>
              </Fold>
            )
          )}

          {runsAgent && (job.kind === 'agent' || job.kind === 'action') && <Talk run={run} job={job} />}

          <Fold title={`Log · ${job.log.length}`} open={false}>
            <ol className="ct-log flex flex-col">
              {job.log.map((line, i) => (
                <li key={i} className="flex gap-2.5 whitespace-pre">
                  <span style={{ color: 'var(--ct-log-time)' }}>{when(line.at)}</span>
                  <span style={{ color: logColor(line.what) }}>{describe(line.what, line.detail)}</span>
                </li>
              ))}
            </ol>
          </Fold>
          {retry.error && <p className="text-xs text-ct-failed">{(retry.error as unknown as AppError).message}</p>}

          {(canRetry || runsAgent) && (
            <div className="mt-auto flex flex-wrap gap-2 border-t border-ct-border pt-3.5">
              {canRetry && (
                <button type="button" className="ct-btn ct-btn-primary" disabled={retry.isPending} onClick={() => retry.mutate()}>
                  {job.hasSession ? 'Resume job' : 'Retry'}
                </button>
              )}
              {runsAgent && (
                <button type="button" className="ct-btn" onClick={() => (onOpenSession && job ? onOpenSession(job.id) : setSessionOpen(true))}>
                  Open agent session
                </button>
              )}
              {(runsAgent || step.kind === 'script') && job && <StopAgent job={job} />}
            </div>
          )}
        </>
      )}

      {sessionOpen && job && (
        <Dialog title={`${step.agent} · ${step.id}${scope ? ` · ${scopeLabel(scope)}` : ''} · attempt ${job.attempt}`} onClose={() => setSessionOpen(false)}>
          <Transcript jobId={job.id} live={job.state === 'running' || job.state === 'waiting'} />
        </Dialog>
      )}
    </div>
  )
}
