import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { api, type AppError, type Proposal } from '@/lib/api'
import { when } from '@/lib/format'

/** After a decision: the proposals, the signals they used up, and the agent type's file. */
function useReload() {
  const queryClient = useQueryClient()
  return () => {
    void queryClient.invalidateQueries({ queryKey: ['runs'] })
    void queryClient.invalidateQueries({ queryKey: ['agents'] })
    void queryClient.invalidateQueries({ queryKey: ['workflows'] })
  }
}

/** The change to the instructions, line by line: what goes in red, what comes in green. */
function Diff({ proposal }: { proposal: Proposal }) {
  const lines = proposal.change?.diff ?? []
  return (
    <div className="overflow-x-auto rounded-md bg-ct-surface py-1.5 text-xs ct-mono" role="group" aria-label="Change to the instructions">
      {lines.map((line, i) => (
        <div
          key={i}
          className="flex gap-2 px-2.5 py-0.5 whitespace-pre-wrap"
          style={
            line.kind === 'add'
              ? { background: 'var(--ct-pill-pass-bg)', color: 'var(--ct-pill-pass)' }
              : line.kind === 'remove'
                ? { background: 'var(--ct-pill-fail-bg)', color: 'var(--ct-pill-fail)' }
                : undefined
          }
        >
          <span aria-hidden className="w-2 shrink-0 select-none">
            {line.kind === 'add' ? '+' : line.kind === 'remove' ? '−' : ''}
          </span>
          <span className="sr-only">{line.kind === 'add' ? 'Added: ' : line.kind === 'remove' ? 'Removed: ' : ''}</span>
          <span className="min-w-0 break-words">{line.text || ' '}</span>
        </div>
      ))}
    </div>
  )
}

/**
 * A proposal waiting for you, in the orange card of what waits on you: what the review proposes and why, the change
 * as the app worked it out, the signals it rests on, and Apply, Edit then apply, Reject with a note, Dismiss.
 */
export function ProposalCard({ proposal, onOpenRun }: { proposal: Proposal; onOpenRun: (runId: string) => void }) {
  const reload = useReload()
  const [mode, setMode] = useState<'read' | 'edit' | 'reject'>('read')
  const [text, setText] = useState(proposal.change?.instructions ?? '')
  const [note, setNote] = useState('')
  const options = { onSuccess: reload }
  const apply = useMutation<Proposal, AppError, boolean>({
    mutationFn: (edited) => api.applyProposal(proposal.id, edited ? { instructions: text, description: proposal.change?.description ?? null } : undefined),
    ...options,
  })
  const reject = useMutation<Proposal, AppError, void>({ mutationFn: () => api.rejectProposal(proposal.id, note), ...options })
  const dismiss = useMutation<Proposal, AppError, void>({ mutationFn: () => api.dismissProposal(proposal.id), ...options })
  const busy = apply.isPending || reject.isPending || dismiss.isPending
  const error = apply.error ?? reject.error ?? dismiss.error
  const answer = proposal.answer
  const change = proposal.change
  if (!answer || !change) return null
  // The signals the edits rest on, each once
  const cited = [...new Set(answer.edits.flatMap((e) => e.signals))].flatMap((id) => proposal.signals.filter((s) => s.id === id))

  return (
    <section
      aria-label={`Proposal for ${proposal.agent}`}
      className="flex flex-col gap-3 rounded-lg border p-4"
      style={{ background: 'var(--ct-wait-card-bg)', borderColor: 'var(--ct-wait-card-border)' }}
    >
      <div className="flex flex-col gap-0.5">
        <span className="text-xs text-ct-text-2">
          Proposed by a review · {proposal.model} · {when(proposal.endedAt)}
        </span>
        <h2 className="text-[15px] font-semibold">{answer.title}</h2>
      </div>
      <p className="text-[13px] whitespace-pre-wrap">{answer.rationale}</p>

      {change.flags.length > 0 && (
        <ul className="flex flex-wrap gap-1.5" aria-label="To notice">
          {change.flags.map((flag) => (
            <li key={flag} className="ct-pill ct-pill-wait">
              {flag}
            </li>
          ))}
        </ul>
      )}

      {mode === 'edit' ? (
        <textarea
          className="ct-input min-h-56 py-2 text-xs leading-relaxed ct-mono"
          aria-label="The instructions to apply"
          value={text}
          onChange={(e) => setText(e.target.value)}
        />
      ) : (
        <Diff proposal={proposal} />
      )}
      {change.description && (
        <p className="text-[13px]">
          <span className="text-ct-text-3">New description: </span>
          {change.description}
        </p>
      )}

      {cited.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="text-xs text-ct-text-3">Rests on</span>
          {cited.map((s) => (
            <button key={s.id} type="button" className="truncate text-left text-xs underline underline-offset-2" onClick={() => onOpenRun(s.runId)}>
              {s.ticketKey ?? s.workflowName} #{s.runNumber}: {s.text}
            </button>
          ))}
        </div>
      )}
      {answer.elsewhere.length > 0 && (
        <div className="flex flex-col gap-1">
          <span className="text-xs text-ct-text-3">Belongs elsewhere, for you to copy</span>
          {answer.elsewhere.map((e, i) => (
            <p key={i} className="text-xs">
              <span className="font-semibold">{e.where}:</span> {e.lesson}
            </p>
          ))}
        </div>
      )}

      {proposal.stale && (
        <p className="text-[13px]" style={{ color: 'var(--ct-waiting)' }}>
          This agent type changed since the review read it, so the proposal can no longer be applied. Review it again, or dismiss this.
        </p>
      )}
      {mode === 'reject' && (
        <input
          className="ct-input"
          autoFocus
          aria-label="What is wrong with it"
          placeholder="What is wrong with it (the next review reads this)"
          value={note}
          onChange={(e) => setNote(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && note.trim() && reject.mutate()}
        />
      )}

      <div className="flex flex-wrap items-center gap-2">
        {mode === 'edit' ? (
          <>
            <button type="button" className="ct-btn ct-btn-sm ct-btn-approve" disabled={busy || proposal.stale || !text.trim()} onClick={() => apply.mutate(true)}>
              Apply my version
            </button>
            <button type="button" className="ct-btn ct-btn-sm" disabled={busy} onClick={() => setMode('read')}>
              Back to the proposal
            </button>
          </>
        ) : (
          <>
            <button type="button" className="ct-btn ct-btn-sm ct-btn-approve" disabled={busy || proposal.stale} onClick={() => apply.mutate(false)}>
              Apply
            </button>
            <button type="button" className="ct-btn ct-btn-sm" disabled={busy || proposal.stale} onClick={() => setMode('edit')}>
              Edit, then apply
            </button>
            <button
              type="button"
              className="ct-btn ct-btn-sm"
              disabled={busy || (mode === 'reject' && !note.trim())}
              onClick={() => (mode === 'reject' ? reject.mutate() : setMode('reject'))}
            >
              {mode === 'reject' ? 'Reject' : 'Reject…'}
            </button>
            <button type="button" className="ct-btn ct-btn-sm ct-btn-ghost" disabled={busy} onClick={() => dismiss.mutate()}>
              Dismiss
            </button>
          </>
        )}
      </div>
      {error && <p className="text-xs text-ct-failed">{error.message}</p>}
    </section>
  )
}
