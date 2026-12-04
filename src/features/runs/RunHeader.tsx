import { openUrl } from '@tauri-apps/plugin-opener'
import { prNumber, type Run } from '@/lib/api'
import { stepState } from '@/lib/steps'
import { duration, folderName, usd, when } from '@/lib/format'
import { useRunSelection } from './useRunSelection'

/** The facts card over the graph: ticket, who started it, when, how long, how far. */
export function RunFacts({ run }: { run: Run }) {
  const done = run.steps.filter((s) => stepState(run, s.id) === 'done').length
  const facts: [string, string][] = [
    ['Started by', run.startedBy],
    ['Started', when(run.startedAt)],
    ['Duration', duration(run.startedAt, run.endedAt)],
    ['Steps', `${done} of ${run.steps.length} done`],
  ]
  if (run.costUsd) facts.push(['Cost', usd(run.costUsd)])
  if (run.request) facts.unshift(['Asked', run.request])

  return (
    <div className="ct-card flex flex-wrap items-center gap-x-6 gap-y-2.5 px-4 py-3 text-[13px]">
      {run.ticket ? (
        <span className="flex min-w-0 items-center gap-1.5">
          <span className="text-ct-text-3">Jira</span>
          {run.ticket.url ? (
            <button
              type="button"
              className="inline-flex min-h-8 items-center font-semibold text-ct-text underline underline-offset-2 ct-mono hover:underline"
              onClick={() => void openUrl(run.ticket!.url)}
            >
              {run.ticket.key}
            </button>
          ) : (
            <span className="font-semibold ct-mono">{run.ticket.key}</span>
          )}
          <span className="truncate">{run.ticket.title}</span>
        </span>
      ) : run.pullRequest ? (
        <span className="flex min-w-0 items-center gap-1.5" title={`${run.pullRequest.headSha} into ${run.pullRequest.baseRef}`}>
          <span className="text-ct-text-3">Pull request</span>
          <button
            type="button"
            className="inline-flex min-h-8 items-center font-semibold text-ct-text underline underline-offset-2 ct-mono hover:underline"
            onClick={() => void openUrl(run.pullRequest!.url)}
          >
            {run.pullRequest.repo}
            {prNumber(run.pullRequest)}
          </button>
          <span className="truncate">{run.pullRequest.title}</span>
        </span>
      ) : (
        <span className="flex min-w-0 items-center gap-1.5" title={run.folder}>
          <span className="text-ct-text-3">Folder</span>
          <span className="truncate font-semibold ct-mono">{folderName(run.folder)}</span>
        </span>
      )}
      {facts.map(([label, value]) => (
        <span key={label}>
          <span className="text-ct-text-3">{label}</span> {value}
        </span>
      ))}
      {run.parentRun && (
        <button type="button" className="ct-btn ml-auto" onClick={() => useRunSelection.getState().select(run.parentRun)}>
          Open the run that launched it
        </button>
      )}
    </div>
  )
}
