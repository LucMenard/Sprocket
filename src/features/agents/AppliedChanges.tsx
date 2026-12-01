import { useMutation } from '@tanstack/react-query'
import { useState } from 'react'
import { ConfirmDialog } from '@/components/ConfirmDialog'
import { api, type AppError, type AppliedChange, type RunCounts } from '@/lib/api'
import { when } from '@/lib/format'
import { useAgentChanges } from '@/lib/queries'
import { Diff } from './ProposalCard'
import { useReload } from './useReload'

const ROWS: { key: keyof Omit<RunCounts, 'runs'>; label: string }[] = [
  { key: 'rejected', label: 'Gates rejected' },
  { key: 'blocking', label: 'Reviews with blocking findings' },
  { key: 'failed', label: 'Failed jobs' },
]

/** The same counts over the same number of runs, before the change and after it. Numbers to read, with no verdict. */
function Counts({ change }: { change: AppliedChange }) {
  const { since, before, after } = change.counts
  if (since === 0) {
    return <p className="text-xs text-ct-text-3">{change.restoredAt ? 'No run used it before it was restored.' : 'No run has used it yet.'}</p>
  }
  if (before.runs === 0) {
    return (
      <p className="text-xs text-ct-text-3">
        {since} {since === 1 ? 'run' : 'runs'} since, and none just before it with the instructions it replaced: nothing to compare with.
      </p>
    )
  }
  return (
    <table className="w-full text-xs">
      <caption className="pb-1 text-left text-ct-text-3">
        Over {after.runs} {after.runs === 1 ? 'run' : 'runs'} before and after
      </caption>
      <thead>
        <tr className="text-ct-text-3">
          <th scope="col" className="text-left font-normal" />
          <th scope="col" className="w-14 text-right font-normal">
            Before
          </th>
          <th scope="col" className="w-14 text-right font-normal">
            After
          </th>
        </tr>
      </thead>
      <tbody>
        {ROWS.map((row) => (
          <tr key={row.key}>
            <th scope="row" className="py-0.5 text-left font-normal">
              {row.label}
            </th>
            <td className="text-right ct-mono">{before[row.key]}</td>
            <td className="text-right ct-mono">{after[row.key]}</td>
          </tr>
        ))}
      </tbody>
    </table>
  )
}

/**
 * The proposals applied to an agent type, newest first: what each changed, how the runs went before and after it,
 * and Restore on the latest one still applied. Restoring puts back the instructions and the description from
 * before it, and asks first when the agent type was edited since.
 */
export function AppliedChanges({ agent }: { agent: string }) {
  const changes = useAgentChanges(agent).data ?? []
  const reload = useReload()
  const [asked, setAsked] = useState<{ id: string; why: string } | null>(null)
  const restore = useMutation<null, AppError, { id: string; force: boolean }>({
    mutationFn: ({ id, force }) => api.restoreProposal(id, force),
    onSuccess: () => {
      setAsked(null)
      reload()
    },
    // Asked first when the agent type was edited since; any other refusal shows on the card
    onError: (e, { id }) => setAsked(e.kind === 'changed' ? { id, why: e.message } : null),
  })
  if (changes.length === 0) return null

  return (
    <div className="flex flex-col gap-2">
      <span className="text-[13px] font-semibold">Applied proposals</span>
      {changes.map((c) => (
        <div key={c.id} className="flex flex-col gap-2 rounded-lg border border-ct-border px-3 py-2.5">
          <div className="flex flex-col gap-0.5">
            <span className="text-[13px] font-medium">{c.title || 'Untitled proposal'}</span>
            <span className="text-xs text-ct-text-3">
              Applied {c.decidedBy ? `by ${c.decidedBy} ` : ''}
              {when(c.decidedAt)}
              {c.restoredAt && ` · restored ${c.restoredBy ? `by ${c.restoredBy} ` : ''}${when(c.restoredAt)}`}
            </span>
          </div>
          <Counts change={c} />
          <details className="text-xs">
            <summary className="cursor-pointer text-ct-text-3">What it changed</summary>
            <div className="pt-1.5">
              <Diff lines={c.diff} />
            </div>
          </details>
          {c.restorable && (
            <button
              type="button"
              className="ct-btn ct-btn-sm self-start"
              disabled={restore.isPending}
              title="Puts back the instructions and description from before this proposal"
              onClick={() => restore.mutate({ id: c.id, force: false })}
            >
              Restore
            </button>
          )}
          {restore.error && restore.error.kind !== 'changed' && restore.variables?.id === c.id && (
            <p className="text-xs text-ct-failed">{restore.error.message}</p>
          )}
        </div>
      ))}
      {asked && (
        <ConfirmDialog
          title="Restore anyway?"
          confirm="Restore"
          busy={restore.isPending}
          onConfirm={() => restore.mutate({ id: asked.id, force: true })}
          onCancel={() => setAsked(null)}
        >
          <p>{asked.why}</p>
          <p>The model, tools, MCP servers and ask policy stay as they are now.</p>
        </ConfirmDialog>
      )}
    </div>
  )
}
