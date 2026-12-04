import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState } from 'react'
import { X } from 'lucide-react'
import { PanelGap } from '@/components/PanelGap'
import { ResizablePanel, ResizablePanelGroup } from '@/components/ui/resizable'
import { Bead, Pill } from '@/features/runs/look'
import { useRuns } from '@/features/runs/useRuns'
import { useRunSelection } from '@/features/runs/useRunSelection'
import { useWorkflows } from '@/features/workflows/useWorkflows'
import { api, type AgentType, type AppError } from '@/lib/api'
import { workLabel } from '@/lib/format'
import { useNav } from '@/lib/nav'
import { useAgentSignals, useMcpServers, useProposals } from '@/lib/queries'
import { agentOf, allSteps } from '@/lib/steps'
import { AgentEditor } from './AgentEditor'
import { AppliedChanges } from './AppliedChanges'
import { ProposalCard } from './ProposalCard'
import { ReviewStatus } from './ReviewStatus'
import { SignalCount, SignalList } from './SignalList'
import { useAgentSelection } from './useAgentSelection'
import { useAgents } from './useAgents'

const NEW_AGENT = { description: null, model: 'claude-sonnet-5-5', ask: 'before-writes' as const, tools: [], mcp: [], instructions: null, board: true, colleagues: true, allowBash: [], limits: {} }

export function AgentsView() {
  const queryClient = useQueryClient()
  const agents = useAgents()
  const workflows = useWorkflows().data?.workflows ?? []
  const runs = useRuns().data ?? []
  const mcpServers = (useMcpServers().data?.servers ?? []).map((s) => s.name)
  const signals = useAgentSignals().data ?? {}
  const proposals = useProposals().data ?? []
  const go = useNav((s) => s.go)
  const selectRun = useRunSelection((s) => s.select)
  const shared = agents.data?.agents ?? []
  // Agent types still defined inside a workflow file
  const local = workflows.flatMap((w) => w.agents.filter((a) => !a.shared).map((agent) => ({ workflow: w, agent })))
  const selected = useAgentSelection((s) => s.selected)
  const setSelected = useAgentSelection((s) => s.select)
  const open = useAgentSelection((s) => s.open)
  const close = useAgentSelection((s) => s.close)
  const [newName, setNewName] = useState<string | null>(null)
  const current = shared.find((a) => `shared/${a.id}` === selected) ?? (selected ? undefined : shared[0])
  const currentLocal = local.find((l) => `local/${l.workflow.id}/${l.agent.id}` === selected)

  const reload = () => {
    void queryClient.invalidateQueries({ queryKey: ['agents'] })
    void queryClient.invalidateQueries({ queryKey: ['workflows'] })
  }
  const create = useMutation<AgentType, AppError, string>({
    mutationFn: (name) => api.saveAgent(name.trim().toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, ''), NEW_AGENT, true),
    onSuccess: (a) => {
      setNewName(null)
      setSelected(`shared/${a.id}`)
      reload()
    },
  })
  const share = useMutation<AgentType, AppError, { workflow: string; id: string }>({
    mutationFn: ({ workflow, id }) => api.shareAgent(workflow, id),
    onSuccess: (a) => {
      setSelected(`shared/${a.id}`)
      reload()
    },
  })

  const shown = current ?? currentLocal?.agent
  // The reviews of the shared agent type shown, newest first, and the proposal waiting for a decision
  const reviews = current ? proposals.filter((p) => p.agent === current.id) : []
  const proposal = reviews.find((p) => p.state === 'pending')
  const openRun = (id: string) => {
    selectRun(id)
    go('runs')
  }
  const usedIn = shown ? workflows.filter((w) => allSteps(w.steps).some((s) => s.agent === shown.id || !!s.team?.members.includes(shown.id)) && w.agents.some((a) => a.id === shown.id && a.shared === shown.shared)) : []
  const working = shown
    ? runs.flatMap((run) =>
        usedIn.some((w) => w.id === run.workflowId)
          ? run.jobs.filter((j) => (j.state === 'running' || j.state === 'waiting') && agentOf(run.steps, j.stepId) === shown.id).map((job) => ({ run, job }))
          : [],
      )
    : []

  // What each agent type does now: the jobs it runs or waits in
  const workOf = (id: string) =>
    runs.flatMap((run) => run.jobs.filter((j) => (j.state === 'running' || j.state === 'waiting') && agentOf(run.steps, j.stepId) === id).map((job) => ({ run, job })))
  const stateOf = (id: string): { state: 'running' | 'waiting' | 'pending'; label: string } => {
    const jobs = workOf(id)
    if (jobs.some((w) => w.job.state === 'running')) return { state: 'running', label: 'Working' }
    if (jobs.length) return { state: 'waiting', label: 'Waiting for you' }
    return { state: 'pending', label: 'Idle' }
  }
  const usedCount = (id: string) => workflows.filter((w) => allSteps(w.steps).some((s) => s.agent === id || !!s.team?.members.includes(id))).length
  const busyCount = shared.filter((a) => stateOf(a.id).state !== 'pending').length
  const isOpen = open && !!shown
  const closeButton = (
    <button
      type="button"
      className="flex size-10 flex-none items-center justify-center rounded-xl text-[var(--mfg)] transition-colors hover:bg-[var(--hover)] hover:text-[var(--fg)]"
      aria-label="Close and show all agent types"
      title="Close and show all agent types"
      onClick={close}
    >
      <X className="size-[18px]" />
    </button>
  )

  const list = (
    <section
      aria-label="Agent types"
      className="flex h-full min-h-0 min-w-0 flex-1 flex-col gap-1 overflow-y-auto rounded-[22px] bg-[var(--panel)] p-3.5"
    >
      <div className="flex items-center gap-2.5 px-2 pt-1.5 pb-2.5">
        <h1 className="text-base font-semibold">Agents</h1>
        <span className="flex-1 truncate text-xs text-[var(--mfg)]">
          {shared.length} type{shared.length === 1 ? '' : 's'} · {busyCount} at work
        </span>
        <button type="button" className="ct-btn ct-btn-sm" onClick={() => setNewName('')}>
          New
        </button>
      </div>
      {newName !== null && (
        <form
          className="flex gap-1.5 px-1 pb-2"
          onSubmit={(e) => {
            e.preventDefault()
            if (newName.trim()) create.mutate(newName)
          }}
        >
          <input className="ct-input h-9" autoFocus placeholder="reviewer" value={newName} onChange={(e) => setNewName(e.target.value)} />
          <button type="submit" className="ct-btn ct-btn-sm ct-btn-primary" disabled={create.isPending}>
            Create
          </button>
        </form>
      )}
      {create.error && <p className="px-2 pb-2 text-xs text-[var(--t-f)]">{create.error.message}</p>}
      {agents.error && <p className="px-2 pb-2 text-xs text-[var(--t-f)]">{(agents.error as unknown as AppError).message}</p>}

      {isOpen ? (
        shared.map((a) => {
          const st = stateOf(a.id)
          return (
            <button key={a.id} type="button" className="ct-row min-h-[52px]" aria-current={a === current ? 'true' : undefined} onClick={() => setSelected(`shared/${a.id}`)}>
              <Initial name={a.id} size={28} />
              <span className="flex min-w-0 flex-1 flex-col gap-px">
                <span className="truncate font-semibold">{a.id}</span>
                <span className="truncate text-xs text-[var(--mfg)]">
                  {a.model} · {st.label}
                </span>
              </span>
              <SignalCount count={signals[a.id]?.length ?? 0} />
              <Bead state={st.state} size={8} />
            </button>
          )
        })
      ) : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3 p-1">
          {shared.map((a) => {
            const st = stateOf(a.id)
            const used = usedCount(a.id)
            return (
              <button key={a.id} type="button" className="lift flex flex-col gap-2.5 rounded-[18px] bg-[var(--raise)] p-4 text-left" onClick={() => setSelected(`shared/${a.id}`)}>
                <span className="flex items-center gap-2.5">
                  <Initial name={a.id} size={32} />
                  <span className="min-w-0 flex-1 truncate text-[15px] font-semibold">{a.id}</span>
                  <Bead state={st.state} size={8} />
                  <span className="text-xs text-[var(--mfg)]">{st.label}</span>
                </span>
                <span className="line-clamp-2 text-[13px] leading-normal text-[var(--mfg)]">{a.description || 'No description.'}</span>
                <span className="flex flex-wrap gap-1">
                  {(a.mcp.length ? a.mcp : a.tools.slice(0, 4)).map((t) => (
                    <span key={t} className="rounded-lg bg-[var(--panel)] px-2 py-0.5 text-xs ct-mono">
                      {t}
                    </span>
                  ))}
                  {!a.mcp.length && !a.tools.length && <span className="text-xs text-[var(--mfg)]">All of Claude Code's tools</span>}
                </span>
                <span className="flex gap-3 text-xs text-[var(--mfg)]">
                  <span className="ct-mono">{a.model}</span>
                  <span className="ml-auto">
                    {used} workflow{used === 1 ? '' : 's'}
                  </span>
                  {(signals[a.id]?.length ?? 0) > 0 && <SignalCount count={signals[a.id].length} />}
                </span>
              </button>
            )
          })}
        </div>
      )}
      {agents.data?.problems.map((p) => (
        <p key={p.file} className="mx-2 rounded-xl bg-[var(--t-f-bg)] p-2 text-xs text-[var(--t-f)]">
          {p.file.split(/[\\/]/).at(-1)}: {p.message}
        </p>
      ))}

      {local.length > 0 && (
        <>
          <span className="mt-3 px-2 pb-1 text-xs font-semibold text-[var(--mfg)]">In workflow files</span>
          {local.map(({ workflow, agent }) => {
            const key = `local/${workflow.id}/${agent.id}`
            return (
              <button key={key} type="button" className="ct-row min-h-[52px]" aria-current={isOpen && key === selected ? 'true' : undefined} onClick={() => setSelected(key)}>
                <Initial name={agent.id} size={28} />
                <span className="flex min-w-0 flex-1 flex-col gap-px">
                  <span className="truncate font-semibold">{agent.id}</span>
                  <span className="truncate text-xs text-[var(--mfg)]">
                    {agent.model} · {workflow.name}
                  </span>
                </span>
              </button>
            )
          })}
        </>
      )}
      {!shared.length && !local.length && agents.data && <p className="px-2 text-[13px] text-[var(--mfg)]">No agent type yet: create one with New.</p>}
    </section>
  )

  if (!isOpen) return <div className="flex h-full min-h-0">{list}</div>
  return (
    <ResizablePanelGroup saveAs="agents" orientation="horizontal" className="min-h-0 flex-1">
      <ResizablePanel id="agents-list" defaultSize="24%" minSize="16%" maxSize="45%">
        {list}
      </ResizablePanel>
      <PanelGap />
      <ResizablePanel id="agents-detail" defaultSize="76%" minSize="45%">
        <section aria-label="Agent type" className="enter flex h-full min-w-0 gap-4 overflow-y-auto rounded-[22px] bg-[var(--panel)] p-[22px]">
          <div className="flex min-w-0 flex-1 flex-col gap-4">
            {current && proposal && <ProposalCard key={proposal.id} proposal={proposal} onOpenRun={openRun} />}
            {current && (
              // Mounted again when the file changes under it (a proposal applied), so it shows what was saved
              <AgentEditor
                key={`${current.id}
    ${current.description ?? ''}
    ${current.instructions ?? ''}`}
                agent={current}
                mcpServers={mcpServers}
                usedBy={usedIn.map((w) => w.name)}
                onDeleted={() => setSelected(null)}
                header={
                  <>
                    <Pill state={stateOf(current.id).state} label={stateOf(current.id).label} />
                    {closeButton}
                  </>
                }
              />
            )}
            {!current && currentLocal && (
              <div className="flex flex-col gap-4">
                <div className="flex items-center gap-3">
                  <Initial name={currentLocal.agent.id} size={44} />
                  <div className="flex min-w-0 flex-1 flex-col gap-0.5">
                    <span className="text-xs text-[var(--mfg)]">Agent type in {currentLocal.workflow.name}</span>
                    <h2 className="truncate text-xl font-semibold">{currentLocal.agent.id}</h2>
                  </div>
                  {closeButton}
                </div>
                <section className="ct-tile flex flex-col gap-3 p-4">
                  <p>
                    This agent type is defined inside the workflow file, so only that workflow can use it and it can't be edited
                    here. Move it to the shared agent types to edit it and use it in other workflows.
                  </p>
                  <p className="text-[13px] text-[var(--mfg)]">
                    {currentLocal.agent.model} · ask {currentLocal.agent.ask} · tools {currentLocal.agent.tools.join(', ') || 'all'} · MCP{' '}
                    {currentLocal.agent.mcp.join(', ') || 'none'}
                  </p>
                  <button
                    type="button"
                    className="ct-btn ct-btn-primary self-start"
                    disabled={share.isPending}
                    onClick={() => share.mutate({ workflow: currentLocal.workflow.id, id: currentLocal.agent.id })}
                  >
                    Move to shared agent types
                  </button>
                  {share.error && <p className="text-[13px] text-[var(--t-f)]">{share.error.message}</p>}
                </section>
              </div>
            )}
          </div>

          <aside aria-label="Usage" className="flex w-[clamp(220px,28%,300px)] flex-none flex-col gap-4 self-start">
            <section className="ct-tile flex flex-col gap-3 p-4">
              <h3 className="text-sm font-semibold">Usage</h3>
              <div className="flex items-baseline gap-2">
                <span className="text-[30px] leading-none font-semibold">{working.length}</span>
                <span className="text-xs text-[var(--mfg)]">at work now</span>
              </div>
              {working.map(({ run, job }) => (
                <button key={job.id} type="button" className="ct-row min-h-10 bg-[var(--raise)]" onClick={() => openRun(run.id)}>
                  <Bead state={job.state} size={8} />
                  <span className="min-w-0 flex-1 truncate font-medium ct-mono">{workLabel(run)}</span>
                  <span className="truncate text-xs text-[var(--mfg)]">{job.stepId}</span>
                </button>
              ))}
              <span className="text-xs font-semibold text-[var(--mfg)]">Used in workflows</span>
              {usedIn.length === 0 && <p className="text-xs text-[var(--mfg)]">Not used in any workflow yet.</p>}
              {usedIn.map((w) => (
                <button key={w.id} type="button" className="ct-row min-h-10 bg-[var(--raise)]" onClick={() => go('workflows')}>
                  <span className="min-w-0 flex-1 truncate font-medium">{w.name}</span>
                  <span className="truncate text-xs text-[var(--mfg)]">
                    {allSteps(w.steps)
                      .filter((s) => s.agent === shown.id || !!s.team?.members.includes(shown.id))
                      .map((s) => s.id)
                      .join(', ')}
                  </span>
                </button>
              ))}
            </section>
            {current && (
              <>
                <SignalList signals={signals[current.id] ?? []} onOpenRun={openRun} />
                <ReviewStatus agent={current.id} signals={(signals[current.id] ?? []).length} latest={reviews[0]} />
                <AppliedChanges agent={current.id} />
              </>
            )}
          </aside>
        </section>
      </ResizablePanel>
    </ResizablePanelGroup>
  )
}

/** An agent type's mark: its first letter on a tile */
function Initial({ name, size }: { name: string; size: number }) {
  return (
    <span
      aria-hidden
      className="flex flex-none items-center justify-center bg-[var(--panel)] font-semibold text-[var(--m3)] shadow-[inset_0_0_0_1px_var(--line)]"
      style={{ width: size, height: size, borderRadius: Math.round(size / 3), fontSize: Math.round(size / 2.6) }}
    >
      {name[0]?.toUpperCase()}
    </span>
  )
}
