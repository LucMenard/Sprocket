import { AppHeader } from '@/components/AppHeader'
import { Loading } from '@/components/Logo'
import { AgentsView } from '@/features/agents/AgentsView'
import { IntegrationsView } from '@/features/integrations/IntegrationsView'
import { OverviewView } from '@/features/overview/OverviewView'
import { CommandPalette, useShortcuts } from '@/features/palette/CommandPalette'
import { RunsView } from '@/features/runs/RunsView'
import { SettingsDialog } from '@/features/settings/SettingsDialog'
import { UpdateNotice } from '@/features/update/UpdateNotice'
import { useRuns, useRunsLive } from '@/features/runs/useRuns'
import { WorkflowsView } from '@/features/workflows/WorkflowsView'
import { useDialogs } from '@/lib/dialogs'
import { useNav, type ViewId } from '@/lib/nav'
import { useProposals } from '@/lib/queries'

const VIEWS: Record<ViewId, () => React.JSX.Element | null> = {
  overview: OverviewView,
  runs: RunsView,
  workflows: WorkflowsView,
  agents: AgentsView,
  integrations: IntegrationsView,
}

export default function App() {
  useRunsLive()
  useShortcuts()
  const { settings, palette, closeSettings } = useDialogs()
  const view = useNav((s) => s.view)
  const View = VIEWS[view]
  // What waits on a person: gates and tool asks in runs, and proposals for agent types
  const proposals = (useProposals().data ?? []).filter((p) => p.state === 'pending').length
  const runsQuery = useRuns()
  const runs = runsQuery.data ?? []
  const waiting = runs.reduce((n, r) => n + r.approvals.length, 0) + proposals
  const busy = runs.some((r) => r.state === 'running')

  return (
    // The V3 canvas: a warm ground with a floating bar and rounded panels on it
    <div className="flex h-screen min-w-0 flex-col gap-3.5 overflow-hidden bg-[var(--ground)] p-3.5 text-ct-text">
      <AppHeader waiting={waiting} busy={busy} />
      <UpdateNotice />
      {/* Each screen lays its own panels on the ground */}
      <main key={view} className="enter flex min-h-0 flex-1 flex-col overflow-x-hidden overflow-y-auto">
        {/* Until the engine has answered once, the mark loading instead of empty screens */}
        {runsQuery.isPending ? <Loading /> : <View />}
      </main>
      {settings && <SettingsDialog initial={settings} onClose={closeSettings} />}
      {palette && <CommandPalette />}
    </div>
  )
}
