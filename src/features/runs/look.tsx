// The V3 canvas's marks for runs and steps: a tone per state, a bead that breathes while something goes, a run's
// stages as bars, and the board's lanes.
import type { JobState, Run, RunState } from '@/lib/api'
import { stepState } from '@/lib/steps'
import { cn } from '@/lib/utils'
import { stateLabel } from './StateBadge'

type State = RunState | JobState | 'pending'

/** The canvas's four tones, and a neutral one for what is over without a verdict or not started */
export function toneOf(state: State): string {
  switch (state) {
    case 'waiting':
    case 'interrupted':
      return 'var(--t-w)'
    case 'running':
    case 'preparing':
      return 'var(--t-r)'
    case 'failed':
    case 'rejected':
      return 'var(--t-f)'
    case 'passed':
    case 'done':
      return 'var(--t-d)'
    default:
      return 'var(--t-n)'
  }
}

const going = (state: State) => state === 'running' || state === 'waiting' || state === 'preparing'

/** A round mark in the state's tone; it breathes while the run or step goes */
export function Bead({ state, size = 10, className }: { state: State; size?: number; className?: string }) {
  const tone = toneOf(state)
  return (
    <span
      aria-hidden
      className={cn('flex-none rounded-full', going(state) && 'pulse', className)}
      style={{ width: size, height: size, background: tone, ['--pc' as string]: `color-mix(in srgb, ${tone} 55%, transparent)` }}
    />
  )
}

/** A state as a pill: its label in its tone */
export function Pill({ state, label }: { state: State; label?: string }) {
  const tone = toneOf(state)
  return (
    <span
      className="inline-flex h-6 items-center rounded-xl px-2.5 text-xs font-semibold whitespace-nowrap"
      style={{ color: tone, background: `color-mix(in srgb, ${tone} 14%, transparent)` }}
    >
      {label ?? stateLabel(state)}
    </span>
  )
}

/** The run's top-level steps, each in its latest state */
export function stagesOf(run: Run): { id: string; state: JobState | 'pending' }[] {
  return run.steps.map((s) => ({ id: s.id, state: stepState(run, s.id) }))
}

/** The stages as short bars, in their tones; the one going sweeps (a row of the board, a list) */
export function StageBars({ run }: { run: Run }) {
  const stages = stagesOf(run)
  return (
    <span aria-hidden className="flex flex-none gap-0.5">
      {stages.map((s) => (
        <span
          key={s.id}
          className={cn('h-1 rounded-sm', going(s.state) && 'run-seg', stages.length > 8 ? (going(s.state) ? 'w-2.5' : 'w-1.5') : going(s.state) ? 'w-4' : 'w-2.5')}
          style={{ backgroundColor: s.state === 'pending' ? 'var(--seg)' : toneOf(s.state) }}
        />
      ))}
    </span>
  )
}

/** The run's stages in full: a bar per stage with its name under it (the run's details) */
export function StageTrack({ run }: { run: Run }) {
  const stages = stagesOf(run)
  return (
    <ol aria-label="Stages" className="grid gap-1.5" style={{ gridTemplateColumns: `repeat(${Math.max(stages.length, 1)}, minmax(0, 1fr))` }}>
      {stages.map((s) => (
        <li key={s.id} className="flex min-w-0 flex-col gap-1.5" title={`${s.id}: ${stateLabel(s.state)}`}>
          <span
            aria-hidden
            className={cn('h-1.5 rounded-full', going(s.state) && 'run-seg')}
            style={{ backgroundColor: s.state === 'pending' ? 'var(--seg)' : toneOf(s.state) }}
          />
          <span className={cn('truncate text-xs', s.state === 'pending' ? 'text-[var(--mfg)]' : 'font-medium')} style={going(s.state) ? { color: toneOf(s.state) } : undefined}>
            {s.id}
          </span>
        </li>
      ))}
    </ol>
  )
}

export type Lane = 'needs' | 'running' | 'failed' | 'done' | 'cancelled'

/** The board's lanes, as the canvas names them; Cancelled shows only when it holds runs */
export const LANES: { id: Lane; label: string; tone: string }[] = [
  { id: 'needs', label: 'Needs you', tone: 'var(--t-w)' },
  { id: 'running', label: 'Running', tone: 'var(--t-r)' },
  { id: 'failed', label: 'Failed', tone: 'var(--t-f)' },
  { id: 'done', label: 'Done', tone: 'var(--t-d)' },
  { id: 'cancelled', label: 'Cancelled', tone: 'var(--t-n)' },
]

/** Where a run stands on the board: an interrupted run needs you too (to retry it or let it go) */
export function laneOf(state: RunState): Lane {
  switch (state) {
    case 'waiting':
    case 'interrupted':
      return 'needs'
    case 'running':
      return 'running'
    case 'failed':
      return 'failed'
    case 'passed':
      return 'done'
    case 'cancelled':
      return 'cancelled'
  }
}

/** A run's title: what it works on (its ticket's or pull request's title, what was asked), else its workflow */
export function runTitle(run: Run): string {
  return run.ticket?.title ?? run.pullRequest?.title ?? run.request ?? run.workflowName
}
