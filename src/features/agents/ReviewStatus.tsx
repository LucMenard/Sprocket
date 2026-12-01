import { useMutation, useQueryClient } from '@tanstack/react-query'
import { api, type AppError, type Proposal } from '@/lib/api'
import { when } from '@/lib/format'

/**
 * "Review this agent type", and what became of its latest review when that isn't a proposal to decide: still
 * going, failed, refused, or nothing to propose. A review needs something to read: at least one signal.
 */
export function ReviewStatus({ agent, signals, latest }: { agent: string; signals: number; latest: Proposal | undefined }) {
  const queryClient = useQueryClient()
  const reload = () => queryClient.invalidateQueries({ queryKey: ['runs'] })
  const review = useMutation<Proposal, AppError, void>({ mutationFn: () => api.reviewAgent(agent), onSuccess: reload })
  const dismiss = useMutation<Proposal, AppError, string>({ mutationFn: (id) => api.dismissProposal(id), onSuccess: reload })
  const reviewing = latest?.state === 'reviewing'
  // A proposal waiting must be decided first, unless the agent type changed under it
  const waiting = latest?.state === 'pending' && !latest.stale
  const why = reviewing ? 'A review is going' : waiting ? 'Decide the proposal first' : signals === 0 ? 'Nothing to review yet' : null

  return (
    <div className="flex flex-col gap-2">
      <button type="button" className="ct-btn ct-btn-sm self-start" disabled={!!why || review.isPending} title={why ?? undefined} onClick={() => review.mutate()}>
        {reviewing ? 'Reviewing…' : 'Review this agent type'}
      </button>
      {review.error && <p className="text-xs text-ct-failed">{review.error.message}</p>}

      {latest?.state === 'reviewing' && (
        <p className="text-xs text-ct-text-3">
          Started {when(latest.createdAt)}, with {latest.model}. Its proposal shows here when it comes.
        </p>
      )}
      {(latest?.state === 'failed' || latest?.state === 'refused') && (
        <p className="text-xs text-ct-text-2">
          <span className="font-semibold">{latest.state === 'failed' ? 'The last review failed' : 'The last review was refused'}</span>
          {latest.answer ? ` ("${latest.answer.title}")` : ''}: {latest.problem}
        </p>
      )}
      {latest?.state === 'empty' && latest.answer && (
        <div className="flex flex-col gap-1.5 rounded-lg border border-ct-border px-3 py-2.5">
          <span className="text-xs font-semibold">The last review proposed nothing</span>
          <p className="text-xs whitespace-pre-wrap text-ct-text-2">{latest.answer.rationale}</p>
          {latest.answer.elsewhere.map((e, i) => (
            <p key={i} className="text-xs">
              <span className="font-semibold">{e.where}:</span> {e.lesson}
            </p>
          ))}
          <button
            type="button"
            className="self-start text-xs text-ct-text-3 underline underline-offset-2"
            disabled={dismiss.isPending}
            onClick={() => dismiss.mutate(latest.id)}
          >
            Dismiss, and close the signals it read
          </button>
          {dismiss.error && <p className="text-xs text-ct-failed">{dismiss.error.message}</p>}
        </div>
      )}
    </div>
  )
}
