import { ApprovalCard } from '@/features/approvals/ApprovalCard'
import { useAgentSelection } from '@/features/agents/useAgentSelection'
import { Bead, StageBars, runTitle } from '@/features/runs/look'
import { useRuns } from '@/features/runs/useRuns'
import { useRunSelection, type RunFilter } from '@/features/runs/useRunSelection'
import { useWorkflows } from '@/features/workflows/useWorkflows'
import { describe, isAttention } from '@/lib/activity'
import type { Run } from '@/lib/api'
import { when, workLabel } from '@/lib/format'
import { useNav } from '@/lib/nav'
import { useActivity, useProposals } from '@/lib/queries'
import { agentOf } from '@/lib/steps'

/** Each agent type, with what it is doing now: the job of a run it is running or waiting in. */
function useAgentsAtWork(runs: Run[]) {
  const workflows = useWorkflows().data?.workflows ?? []
  const ids = [...new Set(workflows.flatMap((w) => w.agents.map((a) => a.id)))].sort()
  return ids.map((id) => {
    const busy = runs.flatMap((run) =>
      run.jobs
        .filter((j) => (j.state === 'running' || j.state === 'waiting') && agentOf(run.steps, j.stepId) === id)
        .map((job) => ({ run, job })),
    )
    return { id, busy }
  })
}

const DAY = 86_400_000

/** A count on the canvas's top row: its label, the number in its tone, what it counts; a click opens that lane */
function Tile({ label, value, sub, tone, spinning, onClick }: { label: string; value: number; sub: string; tone: string; spinning?: boolean; onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} className="lift flex flex-col gap-1 rounded-[20px] bg-[var(--panel)] px-[18px] py-4 text-left">
      <span className="flex items-center gap-2 text-[13px] text-[var(--mfg)]">
        {label}
        {spinning && <span aria-hidden className="v3-spin size-3 rounded-full border-2 border-[var(--seg)]" style={{ borderTopColor: 'var(--t-r)' }} />}
      </span>
      <span className="text-[34px] leading-[1.1] font-semibold" style={{ color: tone }}>
        {value}
      </span>
      <span className="text-xs text-[var(--mfg)]">{sub}</span>
    </button>
  )
}

function Heading({ children, className }: { children: React.ReactNode; className?: string }) {
  return <h2 className={`text-[13px] font-semibold text-[var(--mfg)] ${className ?? ''}`}>{children}</h2>
}

/**
 * The V3 canvas's Overview: four counts that open their lane of the Runs board, what waits on you (approvals in runs
 * and proposals for agent types) and what runs now, each agent type's work, and the latest events.
 */
export function OverviewView() {
  const { data, dataUpdatedAt } = useRuns()
  const runs = data ?? []
  const activity = useActivity(12).data ?? []
  const agents = useAgentsAtWork(runs)
  const go = useNav((s) => s.go)
  const { select, setFilter, close } = useRunSelection()

  const waiting = runs.flatMap((run) => run.approvals.map((approval) => ({ run, approval })))
  // Proposals to improve an agent type, waiting for a decision: decided on the agent type itself
  const proposals = (useProposals().data ?? []).filter((p) => p.state === 'pending')
  const selectAgent = useAgentSelection((s) => s.select)
  const pending = waiting.length + proposals.length
  const running = runs.filter((r) => r.state === 'running' || r.state === 'waiting')
  // "Today" and "this week" as of when the runs were fetched, so rendering stays pure (of the latest 100 runs)
  const today = new Date(dataUpdatedAt).toDateString()
  const failedToday = runs.filter((r) => r.state === 'failed' && new Date(r.startedAt).toDateString() === today).length
  const doneWeek = runs.filter((r) => r.state === 'passed' && dataUpdatedAt - Date.parse(r.endedAt ?? r.startedAt) < 7 * DAY).length
  const openRun = (id: string | null) => {
    if (!id) return
    select(id)
    go('runs')
  }
  const openLane = (lane: RunFilter) => {
    setFilter(lane)
    close()
    go('runs')
  }

  return (
    <div className="flex min-h-full flex-col gap-3.5">
      <div className="grid grid-cols-2 gap-3.5 lg:grid-cols-4">
        <Tile label="Needs you" value={pending} sub="approvals and reviews" tone="var(--t-w)" onClick={() => openLane('needs')} />
        <Tile label="Running" value={running.filter((r) => r.state === 'running').length} sub="agents at work" tone="var(--t-r)" spinning={running.some((r) => r.state === 'running')} onClick={() => openLane('running')} />
        <Tile label="Failed" value={failedToday} sub="today" tone="var(--t-f)" onClick={() => openLane('failed')} />
        <Tile label="Done" value={doneWeek} sub="this week" tone="var(--t-d)" onClick={() => openLane('done')} />
      </div>

      <div className="grid flex-1 grid-cols-[minmax(0,1fr)] gap-3.5 lg:grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)]">
        <section aria-label="Waiting on you" className="flex flex-col gap-3 rounded-[22px] bg-[var(--panel)] p-[18px]">
          <Heading>Waiting on you</Heading>
          {pending === 0 && <span className="py-7 text-center text-[var(--mfg)]">Nothing is waiting on you.</span>}
          {waiting.map(({ run, approval }) => (
            <ApprovalCard key={approval.id} approval={approval} run={run} showRun />
          ))}
          {proposals.map((p) => (
            <div key={p.id} className="flex flex-col gap-2.5 rounded-[16px] bg-[var(--t-w-bg)] p-4">
              <div className="flex items-center gap-2.5">
                <Bead state="waiting" />
                <span className="min-w-0 flex-1 text-[15px] font-semibold">
                  A proposal for the {p.agent} agent type: {p.answer?.title}
                </span>
              </div>
              <span className="text-[13px] text-[var(--mfg)]">
                From a review of its latest runs · {when(p.endedAt)}
                {p.stale ? ' · the agent type changed since' : ''}
              </span>
              <div>
                <button
                  type="button"
                  className="ct-btn"
                  onClick={() => {
                    selectAgent(`shared/${p.agent}`)
                    go('agents')
                  }}
                >
                  Open the proposal
                </button>
              </div>
            </div>
          ))}

          <Heading className="mt-2">Running now</Heading>
          {running.length === 0 && <span className="py-2 text-[13px] text-[var(--mfg)]">No run is going.</span>}
          {running.map((run) => (
            <button key={run.id} type="button" className="ct-row min-h-[46px]" onClick={() => openRun(run.id)}>
              <Bead state={run.state} />
              <span className="flex min-w-0 flex-1 flex-col gap-px">
                <span className="truncate font-semibold">{runTitle(run)}</span>
                <span className="truncate text-xs text-[var(--mfg)]">
                  {run.workflowName} · <span className="ct-mono">{workLabel(run)}</span> · {when(run.startedAt)}
                </span>
              </span>
              <StageBars run={run} />
            </button>
          ))}
          <button type="button" className="ct-btn ct-btn-ghost self-start" onClick={() => openLane('all')}>
            All runs
          </button>
        </section>

        <div className="flex flex-col gap-3.5">
          <section aria-label="Agents" className="flex flex-col gap-3 rounded-[22px] bg-[var(--panel)] p-[18px]">
            <Heading>Agents</Heading>
            {agents.length === 0 && <span className="text-[13px] text-[var(--mfg)]">No agent types: they are defined in workflow files.</span>}
            {agents.map(({ id, busy }) => {
              const first = busy[0]
              return (
                <button
                  key={id}
                  type="button"
                  className="flex items-center gap-2.5 text-left text-[13px] disabled:cursor-default"
                  disabled={!first}
                  onClick={() => openRun(first?.run.id ?? null)}
                  title={first ? `Open ${first.run.workflowName} #${first.run.number}` : undefined}
                >
                  <Bead state={first ? first.job.state : 'pending'} size={8} />
                  <span className="w-24 flex-none truncate font-semibold">{id}</span>
                  <span className="min-w-0 flex-1 truncate text-[var(--mfg)]">
                    {first ? `${first.job.state === 'waiting' ? 'Waiting for you on' : 'Working on'} ${workLabel(first.run)}` : 'Idle'}
                  </span>
                </button>
              )
            })}
          </section>
          <section aria-label="Activity" className="flex flex-1 flex-col gap-3 rounded-[22px] bg-[var(--panel)] p-[18px]">
            <Heading>Activity</Heading>
            {activity.length === 0 && <span className="text-[13px] text-[var(--mfg)]">Nothing has happened yet.</span>}
            <ol className="flex flex-col gap-2.5">
              {activity.map((a, i) => (
                <li key={`${a.at}-${i}`}>
                  <button type="button" className="flex w-full gap-3 text-left text-[13px] leading-[1.45]" onClick={() => openRun(a.runId)}>
                    <span className="w-[72px] flex-none text-xs text-[var(--mfg)] ct-mono">{when(a.at)}</span>
                    <span className="min-w-0">
                      {a.ticketKey ? <span className="font-semibold ct-mono">{a.ticketKey}</span> : a.number != null && <span className="font-semibold">{`${a.workflowName} #${a.number}`}</span>}{' '}
                      <span style={isAttention(a.what) ? { color: 'var(--t-w)' } : undefined}>{describe(a.what, a.detail)}</span>
                    </span>
                  </button>
                </li>
              ))}
            </ol>
          </section>
        </div>
      </div>
    </div>
  )
}
