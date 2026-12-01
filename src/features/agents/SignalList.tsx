import type { Signal, SignalKind } from '@/lib/api'
import { folderName, when } from '@/lib/format'

const KIND: Record<SignalKind, string> = {
  rejection: 'Rejected',
  toolDenied: 'Tool refused',
  failure: 'Failed',
  findings: 'Blocking findings',
  note: 'Note',
}

/** From this many signals on, the list of agent types shows their count */
const SIGNALS_WORTH_A_LOOK = 3

/** The count shown on an agent type in the list. */
export function SignalCount({ count }: { count: number }) {
  if (count < SIGNALS_WORTH_A_LOOK) return null
  return (
    <span
      className="shrink-0 rounded-full px-1.5 text-[11px] leading-4 font-semibold"
      style={{ background: 'var(--lit-bg)', color: 'var(--lit)' }}
      aria-label={`${count} signals from its latest runs`}
    >
      {count}
    </span>
  )
}

/** What went wrong for an agent type in its latest runs, newest first. A signal opens its run. */
export function SignalList({ signals, onOpenRun }: { signals: Signal[]; onOpenRun: (runId: string) => void }) {
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-[13px] font-semibold">From its latest runs</span>
        {signals.length > 0 && <span className="text-xs text-ct-text-3">{signals.length}</span>}
      </div>
      {signals.length === 0 && <p className="text-[13px] text-ct-text-3">Nothing was rejected, refused or failed in its latest runs.</p>}
      {signals.map((s) => (
        <button
          key={s.id}
          type="button"
          className="flex flex-col gap-1 rounded-lg border border-ct-border px-3 py-2.5 text-left hover:bg-ct-subtle"
          onClick={() => onOpenRun(s.runId)}
        >
          <span className="flex items-baseline gap-2 text-xs text-ct-text-3">
            <span className="shrink-0 font-semibold text-ct-text">{KIND[s.kind]}</span>
            <span className="shrink-0 ct-mono">{s.ticketKey ?? folderName(s.folder)}</span>
            {s.step && <span className="truncate">{s.step}</span>}
            <span className="ml-auto shrink-0">{when(s.at)}</span>
          </span>
          <span className="line-clamp-4 text-[13px] break-words whitespace-pre-wrap">{s.text}</span>
          {s.context && <span className="line-clamp-2 text-xs break-words text-ct-text-3">{s.context}</span>}
        </button>
      ))}
    </div>
  )
}
