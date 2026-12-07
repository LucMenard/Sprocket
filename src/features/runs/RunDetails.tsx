import { useMutation, useQueryClient } from '@tanstack/react-query'
import { openUrl } from '@tauri-apps/plugin-opener'
import { X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { FlowGraph } from '@/components/FlowGraph'
import { PanelGap } from '@/components/PanelGap'
import { ResizablePanel, ResizablePanelGroup } from '@/components/ui/resizable'
import { ApprovalCard } from '@/features/approvals/ApprovalCard'
import { describe } from '@/lib/activity'
import { api, prHostName, type AppError, type Job, type Run } from '@/lib/api'
import { duration, startedFrom, when, workLabel } from '@/lib/format'
import { agentOf } from '@/lib/steps'
import { cn } from '@/lib/utils'
import { Board } from './Board'
import { Chats, JobPanel, RunEndsPanel, Talk } from './JobPanel'
import { Bead, Pill, StageTrack, runTitle } from './look'
import { RunFacts } from './RunHeader'
import { Transcript } from './Transcript'
import { useRunSelection } from './useRunSelection'

export type RunTab = 'summary' | 'graph' | 'session' | 'notes'

const live = (j: Job) => j.state === 'running' || j.state === 'waiting'

/** The jobs that hold an agent's session: each step's (and item's) latest attempt, in the order they started */
function sessionJobs(run: Run): Job[] {
  const latest = new Map<string, Job>()
  for (const j of run.jobs) {
    if (j.superseded || !(j.kind === 'agent' || j.kind === 'action' || j.kind === 'member' || j.kind === 'ask')) continue
    if (!j.hasSession && !live(j)) continue
    latest.set(`${j.scope}${j.stepId}`, j)
  }
  return [...latest.values()]
}

/** Who did a job: its agent type, you for an approval, Sprocket for the rest */
function whoOf(run: Run, j: Job): string {
  if (j.kind === 'approval') return 'You'
  return agentOf(run.steps, j.stepId) ?? 'Sprocket'
}

function Initials({ name }: { name: string }) {
  return (
    <span aria-hidden className="flex size-8 flex-none items-center justify-center rounded-full bg-[var(--raise)] text-xs font-semibold shadow-[inset_0_0_0_1px_var(--line)]">
      {name.replace(/[^\p{L}\p{N}]/gu, '').slice(0, 2).toUpperCase() || '?'}
    </span>
  )
}

/** What can be done with the run: cancel it, open what it works on, run it again */
function Actions({ run }: { run: Run }) {
  const queryClient = useQueryClient()
  const select = useRunSelection((s) => s.select)
  const done = () => queryClient.invalidateQueries({ queryKey: ['runs'] })
  const cancel = useMutation({ mutationFn: () => api.cancelRun(run.id), onSettled: done })
  const again = useMutation({
    mutationFn: () =>
      api.startRun({ workflow: run.workflowId, ticket: run.ticket, pullRequest: run.pullRequest, folder: run.folder, startedBy: 'Sprocket', request: run.request ?? undefined }),
    onSuccess: (next) => select(next.id),
    onSettled: done,
  })
  const active = run.state === 'running' || run.state === 'waiting' || run.state === 'interrupted'
  const error = (cancel.error ?? again.error) as unknown as AppError | null
  return (
    <div className="flex flex-wrap items-center gap-2">
      {active && (
        <button type="button" className="ct-btn ct-btn-sm ct-btn-danger" disabled={cancel.isPending} onClick={() => cancel.mutate()}>
          Cancel run
        </button>
      )}
      {run.ticket?.url && (
        <button type="button" className="ct-btn ct-btn-sm" onClick={() => void openUrl(run.ticket!.url)}>
          Open in Jira
        </button>
      )}
      {run.pullRequest && (
        <button type="button" className="ct-btn ct-btn-sm" onClick={() => void openUrl(run.pullRequest!.url)}>
          Open on {prHostName(run.pullRequest)}
        </button>
      )}
      <button type="button" className="ct-btn ct-btn-sm" disabled={again.isPending || active} onClick={() => again.mutate()}>
        Run again
      </button>
      {run.parentRun && (
        <button type="button" className="ct-btn ct-btn-sm ct-btn-ghost" onClick={() => select(run.parentRun)}>
          Open the run that launched it
        </button>
      )}
      {error && <span className="text-xs text-[var(--t-f)]">{error.message}</span>}
    </div>
  )
}

/** The run at a glance: what waits on you, the facts, each job, and what happened, latest first */
function Summary({ run, onSession }: { run: Run; onSession: (job: Job) => void }) {
  const jobs = run.jobs.filter((j) => !j.superseded && j.kind !== 'chat')
  const failed = jobs.filter((j) => j.error && (j.state === 'failed' || j.state === 'interrupted'))
  const sessions = new Set(sessionJobs(run).map((j) => j.id))
  const log = run.jobs
    .flatMap((j) => j.log.map((l) => ({ ...l, job: j })))
    .sort((a, b) => Date.parse(b.at) - Date.parse(a.at))
    .slice(0, 14)
  return (
    <div className="enter flex flex-col gap-5">
      {run.approvals.map((a) => (
        <ApprovalCard key={a.id} approval={a} run={run} />
      ))}
      {failed.map((j) => (
        <div key={j.id} className="flex flex-col gap-1 rounded-[16px] bg-[var(--raise)] p-4">
          <span className="flex items-center gap-2.5 font-semibold">
            <Bead state={j.state} />
            {j.stepId} {j.state === 'interrupted' ? 'was interrupted' : 'failed'}
          </span>
          <span className="text-[13px] leading-normal" style={{ color: 'var(--t-f)' }}>
            {j.error}
          </span>
          <span className="text-xs text-[var(--mfg)]">Open it in the graph to retry it.</span>
        </div>
      ))}
      <RunFacts run={run} />
      <div className="flex flex-col gap-2">
        <span className="text-xs font-semibold text-[var(--mfg)]">Jobs</span>
        {jobs.length === 0 && <span className="text-[13px] text-[var(--mfg)]">None started yet.</span>}
        {jobs.map((j) => (
          <button
            key={j.id}
            type="button"
            className="ct-row min-h-10 text-[13px]"
            title={sessions.has(j.id) ? 'Open its agent session' : undefined}
            disabled={!sessions.has(j.id)}
            onClick={() => onSession(j)}
          >
            <Bead state={j.state} size={8} />
            <span className="min-w-0 flex-1 truncate font-medium">
              {j.stepId}
              {j.scope && <span className="ml-1.5 text-xs text-[var(--mfg)] ct-mono">{j.scope.replace(/\/$/, '')}</span>}
            </span>
            <span className="text-[var(--mfg)]">{whoOf(run, j)}</span>
            <span className="w-16 text-right text-xs text-[var(--mfg)] ct-mono">{live(j) ? (j.state === 'waiting' ? 'waiting' : 'running') : duration(j.startedAt, j.endedAt)}</span>
            <span className={cn('w-14 text-right text-xs font-semibold', sessions.has(j.id) ? 'text-[var(--t-r)]' : 'invisible')}>Session</span>
          </button>
        ))}
      </div>
      <div className="flex flex-col gap-2.5">
        <span className="text-xs font-semibold text-[var(--mfg)]">Activity</span>
        {log.map((l, i) => (
          <div key={i} className="flex gap-3 text-[13px]">
            <span className="w-[72px] flex-none text-xs text-[var(--mfg)] ct-mono">{when(l.at)}</span>
            <span className="min-w-0">
              <span className="font-semibold">{l.job.stepId}</span> {describe(l.what, l.detail)}
            </span>
          </div>
        ))}
      </div>
    </div>
  )
}

/** One agent's session: what it said and did, live while it works, and a box to talk with it */
function Session({ run, jobId, onPick, onGraph }: { run: Run; jobId: string | null; onPick: (id: string) => void; onGraph: (stepId: string) => void }) {
  const jobs = sessionJobs(run)
  const job = jobs.find((j) => j.id === jobId) ?? jobs.find(live) ?? jobs.at(-1)
  if (!job) return <p className="enter text-[13px] text-[var(--mfg)]">No agent has a session in this run yet.</p>
  const agent = whoOf(run, job)
  return (
    <div className="enter flex min-h-[420px] flex-1 flex-col gap-3">
      {jobs.length > 8 ? (
        <select className="ct-input max-w-md" aria-label="Agent session to show" value={job.id} onChange={(e) => onPick(e.target.value)}>
          {jobs.map((j) => (
            <option key={j.id} value={j.id}>
              {j.stepId}
              {j.scope ? ` ${j.scope.replace(/\/$/, '')}` : ''} · {whoOf(run, j)}
            </option>
          ))}
        </select>
      ) : jobs.length > 1 && (
        <div role="group" aria-label="Agent sessions in this run" className="flex flex-wrap gap-1.5">
          {jobs.map((j) => (
            <button key={j.id} type="button" className="ct-chip flex items-center gap-1.5" aria-pressed={j.id === job.id} onClick={() => onPick(j.id)}>
              <Bead state={j.state} size={7} />
              {j.stepId}
              {j.scope && <span className="ct-mono">{j.scope.replace(/\/$/, '')}</span>}
            </button>
          ))}
        </div>
      )}
      <div className="flex min-h-0 flex-1 flex-col overflow-hidden rounded-[16px] bg-[var(--panel)] shadow-[inset_0_0_0_1px_var(--line)]">
        <div className="flex items-center gap-3 border-b border-[var(--line)] px-4 py-3">
          <Initials name={agent} />
          <div className="flex min-w-0 flex-1 flex-col">
            <span className="font-semibold">{agent}</span>
            <span className="text-xs text-[var(--mfg)]">
              {job.stepId} · {duration(job.startedAt, job.endedAt) || 'starting'}
            </span>
          </div>
          <Pill state={job.state} />
          <button type="button" className="ct-btn ct-btn-sm ct-btn-ghost" onClick={() => onGraph(job.stepId.split('~')[0])}>
            Show in graph
          </button>
        </div>
        <ResizablePanelGroup
          saveAs="run-session"
          panelIds={job.kind === 'agent' || job.kind === 'action' ? ['session-messages', 'session-talk'] : ['session-messages']}
          orientation="vertical"
          className="min-h-0 flex-1"
        >
          <ResizablePanel id="session-messages" defaultSize="72%" minSize="25%" className="flex min-h-0 flex-col">
        <Follow key={job.id}>
          <Transcript jobId={job.id} live={live(job)} />
          <Chats run={run} job={job} />
          {live(job) && job.state === 'running' && (
            <div className="flex items-center gap-2 text-[13px] text-[var(--mfg)]">
              <span className="typing" aria-hidden>
                <i />
                <i />
                <i />
              </span>
              {agent} is working…
            </div>
          )}
        </Follow>
          </ResizablePanel>
          {(job.kind === 'agent' || job.kind === 'action') && (
            <>
              <PanelGap vertical />
              <ResizablePanel id="session-talk" defaultSize="28%" minSize="132px" maxSize="65%" className="flex min-h-0 flex-col overflow-y-auto border-t border-[var(--line)] p-3">
                <Talk run={run} job={job} bare />
              </ResizablePanel>
            </>
          )}
        </ResizablePanelGroup>
      </div>
    </div>
  )
}

/** The session's messages, kept scrolled to the newest while you are at the bottom */
function Follow({ children }: { children: React.ReactNode }) {
  const ref = useRef<HTMLDivElement>(null)
  const stick = useRef(true)
  useEffect(() => {
    const el = ref.current
    if (!el) return
    el.scrollTop = el.scrollHeight
    const watch = new MutationObserver(() => {
      if (stick.current) el.scrollTop = el.scrollHeight
    })
    watch.observe(el, { childList: true, subtree: true, characterData: true })
    return () => watch.disconnect()
  }, [])
  return (
    <div
      ref={ref}
      role="log"
      aria-label="Agent session"
      className="flex min-h-0 flex-1 flex-col gap-2.5 overflow-y-auto p-4"
      onScroll={(e) => {
        const el = e.currentTarget
        stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 48
      }}
    >
      {children}
    </div>
  )
}

/** The run's workflow as a graph, each block in its state; a click shows the block's step beside it */
function Graph({
  run,
  flow,
  node,
  onNode,
  onOpenSession,
}: {
  run: Run
  flow: Parameters<typeof FlowGraph>[0]['flow']
  node: string
  onNode: (id: string) => void
  onOpenSession: (jobId: string) => void
}) {
  return (
    <ResizablePanelGroup saveAs="run-graph" orientation="horizontal" className="enter min-h-[420px] flex-1">
      <ResizablePanel id="graph-canvas" defaultSize="62%" minSize="30%" className="ct-canvas min-w-0 overflow-hidden rounded-[16px]">
        <FlowGraph key={run.id} mode="run" flow={flow} selected={node} onSelect={onNode} />
      </ResizablePanel>
      <PanelGap />
      <ResizablePanel id="graph-step" defaultSize="38%" minSize="22%" maxSize="65%" className="flex min-w-0">
      <aside aria-label="Step details" className="min-w-0 flex-1 overflow-y-auto rounded-[16px] bg-[var(--raise)] p-4">
        {node === '$trigger' || node === '$end' ? (
          <RunEndsPanel run={run} which={node === '$trigger' ? 'trigger' : 'end'} />
        ) : (
          <JobPanel key={`${run.id}-${node}`} run={run} stepId={node} onOpenSession={onOpenSession} />
        )}
      </aside>
      </ResizablePanel>
    </ResizablePanelGroup>
  )
}

/**
 * A run's details, beside the list (the V3 canvas): what it is and how it stands, its stages, and four tabs: the
 * summary, the graph with the chosen step beside it, the agents' sessions, and the run's notes (its board).
 */
export function RunDetails({
  run,
  flow,
  node,
  onNode,
  tab,
  onTab,
}: {
  run: Run
  flow: Parameters<typeof FlowGraph>[0]['flow']
  node: string
  onNode: (id: string) => void
  tab: RunTab
  onTab: (tab: RunTab) => void
}) {
  const close = useRunSelection((s) => s.close)
  const [sessionJob, setSessionJob] = useState<string | null>(null)
  const tabs: [RunTab, string][] = [
    ['summary', 'Summary'],
    ['graph', 'Graph'],
    ['session', 'Agent session'],
    ...(run.board || run.notes.length ? ([['notes', `Notes${run.notes.length ? ` · ${run.notes.length}` : ''}`]] as [RunTab, string][]) : []),
  ]
  return (
    <div className="flex h-full flex-col gap-5 overflow-y-auto p-[22px]">
      <div className="flex items-start gap-3">
        <div className="flex min-w-0 flex-1 flex-col gap-1.5">
          <span className="flex flex-wrap items-center gap-2 text-[13px] text-[var(--mfg)]">
            {run.workflowName} <span className="ct-mono">#{run.number}</span>
            <Pill state={run.state} />
          </span>
          <h2 className="line-clamp-2 text-xl leading-[1.3] font-semibold" title={runTitle(run)}>
            {runTitle(run)}
          </h2>
          <span className="text-[13px] text-[var(--mfg)]">
            <span className="ct-mono">{workLabel(run)}</span> · {startedFrom(run)} · {when(run.startedAt)}
          </span>
        </div>
        <button
          type="button"
          className="flex size-10 flex-none items-center justify-center rounded-xl text-[var(--mfg)] transition-colors hover:bg-[var(--hover)] hover:text-[var(--fg)]"
          aria-label="Close details and show the board"
          title="Close and show the board"
          onClick={close}
        >
          <X className="size-[18px]" />
        </button>
      </div>
      <Actions run={run} />
      <StageTrack run={run} />
      <div role="tablist" aria-label="Run sections" className="flex gap-0.5 self-start rounded-[14px] bg-[var(--raise)] p-1">
        {tabs.map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="tab"
            aria-selected={tab === id}
            onClick={() => onTab(id)}
            className={cn(
              'h-9 rounded-[10px] px-4 text-[13px] font-semibold transition-colors',
              tab === id ? 'bg-[var(--panel)] text-[var(--fg)] shadow-[0_1px_3px_rgba(0,0,0,0.18)]' : 'text-[var(--mfg)] hover:text-[var(--fg)]',
            )}
          >
            {label}
          </button>
        ))}
      </div>
      {tab === 'summary' && (
        <Summary
          run={run}
          onSession={(j) => {
            setSessionJob(j.id)
            onTab('session')
          }}
        />
      )}
      {tab === 'graph' && (
        <Graph
          run={run}
          flow={flow}
          node={node}
          onNode={onNode}
          onOpenSession={(jobId) => {
            setSessionJob(jobId)
            onTab('session')
          }}
        />
      )}
      {tab === 'session' && (
        <Session
          run={run}
          jobId={sessionJob}
          onPick={setSessionJob}
          onGraph={(stepId) => {
            onNode(stepId)
            onTab('graph')
          }}
        />
      )}
      {tab === 'notes' && (
        <div className="enter">
          <Board run={run} enabled={run.board} />
        </div>
      )}
    </div>
  )
}
