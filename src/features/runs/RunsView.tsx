import { ChevronRight, Plus } from 'lucide-react'
import { useState } from 'react'
import { PanelGap } from '@/components/PanelGap'
import { ResizablePanel, ResizablePanelGroup } from '@/components/ui/resizable'
import { designSub, workflowFlow, type FlowNode } from '@/lib/flow'
import { type AppError, type Run } from '@/lib/api'
import { when, workLabel } from '@/lib/format'
import { currentJobs, findPlace, stepState } from '@/lib/steps'
import { cn } from '@/lib/utils'
import { Bead, LANES, StageBars, laneOf, runTitle, type Lane } from './look'
import { RunDetails, type RunTab } from './RunDetails'
import { StartRunForm } from './StartRunForm'
import { useRunLimit, useRuns } from './useRuns'
import { useRunSelection, type RunFilter } from './useRunSelection'

/** How many items the loops of a step have had, in the places they ran. */
function itemCount(run: Run, loopId: string) {
  return currentJobs(run, loopId).reduce((n, j) => n + (Array.isArray(j.data) ? j.data.length : 0), 0)
}

/** The run's workflow as a graph, each node in the state of its step's jobs. */
function runFlow(run: Run) {
  return workflowFlow(
    run.steps,
    'run',
    (s) => {
      const jobs = currentJobs(run, s.id)
      const state = stepState(run, s.id)
      const loop = findPlace(run.steps, s.id)?.loops.at(-1)
      const attempts = run.jobs.filter((j) => j.stepId === s.id).length
      const node: Partial<FlowNode> = { state, sub: designSub(s) }
      if (s.kind === 'condition') {
        const took = jobs.at(-1)?.output === 'then' ? 'then' : jobs.at(-1)?.output === 'else' ? 'else' : undefined
        node.took = took
        if (took) node.sub = `Took ${took === 'then' ? 'yes' : 'no'} · ${s.if}`
      } else if (s.kind === 'switch') {
        const took = jobs.at(-1)?.state === 'done' ? (jobs.at(-1)?.output ?? undefined) : undefined
        node.took = took
        if (took) node.sub = `Took ${took} · ${s.switch}`
      } else if (s.kind === 'script' && jobs.at(-1)?.state === 'done') {
        const code = (jobs.at(-1)?.data as { exit_code?: number } | null)?.exit_code
        if (code != null) node.badge = `exit ${code}`
        if (attempts > 1) node.badge = `exit ${code} · ×${attempts}`
      } else if (s.kind === 'team') {
        const working = run.jobs.filter((j) => j.kind === 'member' && j.stepId.startsWith(`${s.id}~`) && (j.state === 'running' || j.state === 'waiting'))
        if (working.length) node.badge = `${working.length} at work`
      } else if (s.kind === 'forEach') {
        const total = itemCount(run, s.id)
        if (jobs.length) node.badge = `${total} item${total === 1 ? '' : 's'}`
      } else if (loop) {
        const total = itemCount(run, loop.id)
        if (total) node.badge = `${jobs.filter((j) => j.state === 'done').length}/${total}`
      } else if (attempts > 1) {
        node.badge = `×${attempts}`
      }
      return node
    },
    {
      trigger: { state: 'done', sub: `Started by ${run.startedBy}` },
      end: {
        sub: 'Run passes',
        state: run.state === 'passed' ? 'done' : run.state === 'failed' || run.state === 'cancelled' ? run.state : 'pending',
      },
    },
  )
}

/** The step to show first: the one that needs you, else the one running, else the last that ran. */
function defaultNode(run: Run) {
  const waiting = run.approvals[0]?.jobId
  const current = run.jobs.filter((j) => !j.superseded)
  const job = current.find((j) => j.id === waiting) ?? current.find((j) => j.state === 'running') ?? current.at(-1)
  // A colleague's job shows under the step that asked
  return job?.stepId.split('~')[0] ?? '$trigger'
}

/** The runs a filter keeps: one lane's, or all */
function inFilter(run: Run, filter: RunFilter) {
  return filter === 'all' || laneOf(run.state) === filter
}

/** A run on the board: what it works on, its workflow and number, when, and its stages */
function RunCard({ run, onPick }: { run: Run; onPick: () => void }) {
  return (
    <button type="button" onClick={onPick} className="lift flex w-full flex-col gap-2 rounded-[14px] bg-[var(--raise)] p-3 text-left">
      <span className="flex items-start gap-2">
        <Bead state={run.state} size={8} className="mt-1.5" />
        <span className="line-clamp-2 min-w-0 flex-1 text-[13px] leading-snug font-semibold">{runTitle(run)}</span>
      </span>
      <span className="flex items-center gap-2 text-xs text-[var(--mfg)]">
        <span className="min-w-0 flex-1 truncate">
          <span className="ct-mono">{workLabel(run)}</span> · {when(run.startedAt)}
        </span>
        <StageBars run={run} />
      </span>
    </button>
  )
}

/** The board: a column per lane, its runs grouped by workflow; a group folds */
function RunBoard({ runs, filter, onPick }: { runs: Run[]; filter: RunFilter; onPick: (id: string) => void }) {
  const [folded, setFolded] = useState<Set<string>>(new Set())
  const lanes = LANES.filter((l) => (filter === 'all' ? l.id !== 'cancelled' || runs.some((r) => laneOf(r.state) === 'cancelled') : l.id === filter))
  const toggle = (key: string) =>
    setFolded((f) => {
      const next = new Set(f)
      if (!next.delete(key)) next.add(key)
      return next
    })
  return (
    <div className="grid min-h-0 flex-1 gap-3.5 overflow-x-auto" style={{ gridTemplateColumns: `repeat(${lanes.length}, minmax(240px, 1fr))` }}>
      {lanes.map((lane) => {
        const mine = runs.filter((r) => laneOf(r.state) === lane.id)
        const groups = [...mine.reduce((m, r) => m.set(r.workflowId, [...(m.get(r.workflowId) ?? []), r]), new Map<string, Run[]>()).values()]
        return (
          <section key={lane.id} aria-label={lane.label} className="flex min-h-0 flex-col gap-2.5 overflow-y-auto rounded-[18px] bg-[var(--ground)] p-3">
            <h3 className="flex items-center gap-2 px-1 text-[13px] font-semibold">
              <span aria-hidden className="size-2 rounded-full" style={{ background: lane.tone }} />
              {lane.label}
              <span className="text-[var(--mfg)]">{mine.length}</span>
            </h3>
            {mine.length === 0 && <span className="px-1 py-3 text-xs text-[var(--mfg)]">None.</span>}
            {groups.map((group) => {
              const key = `${lane.id}/${group[0].workflowId}`
              const shut = folded.has(key)
              return (
                <div key={key} className="flex flex-col gap-2">
                  <button
                    type="button"
                    aria-expanded={!shut}
                    onClick={() => toggle(key)}
                    className="flex items-center gap-1.5 px-1 text-left text-xs font-semibold text-[var(--mfg)] hover:text-[var(--fg)]"
                  >
                    <ChevronRight className={cn('size-3.5 transition-transform', !shut && 'rotate-90')} />
                    <span className="min-w-0 flex-1 truncate">{group[0].workflowName}</span>
                    {group.length}
                  </button>
                  {!shut && group.map((r) => <RunCard key={r.id} run={r} onPick={() => onPick(r.id)} />)}
                </div>
              )
            })}
          </section>
        )
      })}
    </div>
  )
}

/** The list beside an open run: a row per run, the open one marked */
function RunList({ runs, selected, onPick }: { runs: Run[]; selected?: string; onPick: (id: string) => void }) {
  return (
    <div className="flex flex-col gap-0.5 overflow-y-auto">
      {runs.map((r) => (
        <button key={r.id} type="button" className="ct-row min-h-14" aria-current={r.id === selected ? 'true' : undefined} onClick={() => onPick(r.id)}>
          <Bead state={r.state} />
          <span className="flex min-w-0 flex-1 flex-col gap-1">
            <span className="truncate text-[13px] font-semibold">{runTitle(r)}</span>
            <span className="flex items-center gap-2 text-xs text-[var(--mfg)]">
              <span className="min-w-0 flex-1 truncate">
                {r.workflowName} <span className="ct-mono">#{r.number}</span> · {when(r.startedAt)}
              </span>
              <StageBars run={r} />
            </span>
          </span>
        </button>
      ))}
      {runs.length === 0 && <p className="px-2.5 py-2 text-[13px] text-[var(--mfg)]">No runs here.</p>}
    </div>
  )
}

/**
 * The V3 canvas's Runs: with no run open, a board of lanes (needs you, running, failed, done); with one open, the list
 * beside its details. The chips narrow both to one lane; "+" starts a run.
 */
export function RunsView() {
  const { data, error } = useRuns()
  const { limit, more } = useRunLimit()
  const runs = data ?? []
  const { selected, open, filter, select, setFilter, starting: startWith, start, stopStarting } = useRunSelection()
  const starting = startWith !== null
  const [nodeByRun, setNodeByRun] = useState<Record<string, string>>({})
  const [tab, setTab] = useState<RunTab>('summary')
  const run = open ? runs.find((r) => r.id === selected) : undefined
  const node = run ? (nodeByRun[run.id] ?? defaultNode(run)) : '$trigger'
  const shown = runs.filter((r) => inFilter(r, filter))
  const count = (lane: Lane) => runs.filter((r) => laneOf(r.state) === lane).length
  const chips: [RunFilter, string, number][] = [
    ['all', 'All', runs.length],
    ...LANES.filter((l) => l.id !== 'cancelled' || count('cancelled') > 0).map((l) => [l.id, l.label, count(l.id)] as [RunFilter, string, number]),
  ]
  const pick = (id: string) => {
    if (id !== selected) setTab('summary')
    select(id)
  }
  const side = starting || run

  const list = (
    <section
      aria-label="Runs"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col gap-3.5 rounded-[22px] bg-[var(--panel)] p-[18px]"
    >
      <div className="flex items-center gap-3">
        <div className="flex min-w-0 flex-1 flex-col">
          <h1 className="text-lg font-semibold">Runs</h1>
          <span className="truncate text-xs text-[var(--mfg)]">
            {count('running')} running · {count('needs')} need{count('needs') === 1 ? 's' : ''} you · latest {runs.length}
          </span>
        </div>
        <button type="button" className="ct-btn ct-btn-approve h-9 px-3" aria-label="Start a run" title="Start a run" onClick={() => start()}>
          <Plus className="size-4" />
          {!side && 'Start a run'}
        </button>
      </div>
      <div role="group" aria-label="Filter runs" className="flex flex-wrap gap-1.5">
        {chips.map(([id, label, n]) => (
          <button key={id} type="button" className="ct-chip" aria-pressed={filter === id} onClick={() => setFilter(id)}>
            {label} <span className="opacity-70">{n}</span>
          </button>
        ))}
      </div>
      {error && <p className="text-[13px] text-[var(--t-f)]">{(error as unknown as AppError).message}</p>}
      {side ? <RunList runs={shown} selected={starting ? undefined : run?.id} onPick={pick} /> : <RunBoard runs={shown} filter={filter} onPick={pick} />}
      {/* The engine sends the latest finished runs: when it sent as many as asked, there may be older ones */}
      {runs.filter((r) => !['running', 'waiting', 'interrupted'].includes(r.state)).length >= limit && (
        <button type="button" className="ct-btn ct-btn-sm ct-btn-ghost self-center" onClick={more}>
          Show older runs
        </button>
      )}
    </section>
  )

  if (!side) return <div className="flex h-full min-h-0">{list}</div>
  return (
    <ResizablePanelGroup saveAs="runs" orientation="horizontal" className="min-h-0 flex-1">
      <ResizablePanel id="runs-list" defaultSize="28%" minSize="18%" maxSize="55%">
        {list}
      </ResizablePanel>
      <PanelGap />
      <ResizablePanel id="runs-details" defaultSize="72%" minSize="40%">
        <section aria-label={starting ? 'Start a run' : 'Run details'} className="enter h-full min-w-0 overflow-y-auto rounded-[22px] bg-[var(--panel)]">
          {starting || !run ? (
            <div className="max-w-xl p-[22px]">
              <StartRunForm
                key={startWith}
                initialWorkflow={startWith || undefined}
                onStarted={(r) => {
                  setTab('summary')
                  select(r.id)
                }}
                onCancel={stopStarting}
              />
            </div>
          ) : (
            <RunDetails
              key={run.id}
              run={run}
              flow={runFlow(run)}
              node={node}
              onNode={(id) => setNodeByRun((m) => ({ ...m, [run.id]: id }))}
              tab={tab}
              onTab={setTab}
            />
          )}
        </section>
      </ResizablePanel>
    </ResizablePanelGroup>
  )
}
