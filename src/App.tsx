import { AppHeader } from '@/components/AppHeader'
import { AgentsView } from '@/features/agents/AgentsView'
import { IntegrationsView } from '@/features/integrations/IntegrationsView'
import { OverviewView } from '@/features/overview/OverviewView'
import { RunsView } from '@/features/runs/RunsView'
import { UpdateNotice } from '@/features/update/UpdateNotice'
import { useRuns, useRunsLive } from '@/features/runs/useRuns'
import { WorkflowsView } from '@/features/workflows/WorkflowsView'
import { useNav, type ViewId } from '@/lib/nav'
import { useProposals } from '@/lib/queries'

const VIEWS: Record<ViewId, () => React.JSX.Element | null> = {
  overview: OverviewView,
  runs: RunsView,
  workflows: WorkflowsView,
  agents: AgentsView,
  integrations: IntegrationsView,
}

/** The screens drawn as panels on the ground, as on the V3 canvas */
const OWN_PANELS = new Set<ViewId>(['overview', 'runs'])

export default function App() {
  useRunsLive()
  const view = useNav((s) => s.view)
  const View = VIEWS[view]
  // What waits on a person: gates and tool asks in runs, and proposals for agent types
  const proposals = (useProposals().data ?? []).filter((p) => p.state === 'pending').length
  const runs = useRuns().data ?? []
  const waiting = runs.reduce((n, r) => n + r.approvals.length, 0) + proposals
  const busy = runs.some((r) => r.state === 'running')

  return (
    // The V3 canvas: a warm ground with a floating bar and rounded panels on it
    <div className="flex h-screen flex-col gap-3.5 bg-[var(--ground)] p-3.5 text-ct-text">
      <AppHeader waiting={waiting} busy={busy} />
      <UpdateNotice />
      {/* Overview and Runs lay their own panels on the ground; the other screens sit in one */}
      <main key={view} className={OWN_PANELS.has(view) ? 'enter flex min-h-0 flex-1 flex-col overflow-y-auto' : 'enter min-h-0 flex-1 overflow-y-auto rounded-[22px] bg-[var(--panel)]'}>
        <View />
      </main>
    </div>
  )
}
