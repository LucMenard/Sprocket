import { useMutation, useQueryClient } from '@tanstack/react-query'
import { useState, type ReactNode } from 'react'
import { Switch } from '@/components/Switch'
import { Bead, Pill } from '@/features/runs/look'
import { useWorkflows } from '@/features/workflows/useWorkflows'
import { api, type AppError, type Workflow } from '@/lib/api'
import { cn } from '@/lib/utils'
import { when } from '@/lib/format'
import { useNav } from '@/lib/nav'
import { useMcpServers, useStatus, useTracketConnection } from '@/lib/queries'

const mcpState = (status: string) => (status === 'connected' ? 'passed' : status === 'pending' ? 'waiting' : status === 'failed' ? 'failed' : 'pending')

function CopyToken() {
  const [copied, setCopied] = useState(false)
  return (
    <button
      type="button"
      className="ct-btn ct-btn-sm ct-btn-approve"
      onClick={async () => {
        await navigator.clipboard.writeText(await api.apiToken())
        setCopied(true)
        setTimeout(() => setCopied(false), 1500)
      }}
    >
      {copied ? 'Copied' : 'Copy token'}
    </button>
  )
}

/** An app or a tool, as a card: its mark, name and state, what it does, then a detail line */
function AppCard({ name, mono, state, what, detail, action }: { name: string; mono?: boolean; state: ReactNode; what: ReactNode; detail?: ReactNode; action?: ReactNode }) {
  return (
    <div className="flex flex-col gap-2.5 rounded-2xl bg-[var(--raise)] p-4">
      <div className="flex items-center gap-2.5">
        <span
          aria-hidden
          className="flex size-8 flex-none items-center justify-center rounded-[11px] bg-[var(--panel)] text-[13px] font-semibold text-[var(--m3)] shadow-[inset_0_0_0_1px_var(--line)]"
        >
          {name[0]?.toUpperCase()}
        </span>
        <span className={`min-w-0 flex-1 truncate text-[15px] font-semibold ${mono ? 'ct-mono' : ''}`}>{name}</span>
        {state}
      </div>
      <span className="text-[13px] leading-normal text-[var(--mfg)]">{what}</span>
      {(detail || action) && (
        <div className="flex items-center gap-2 text-xs text-[var(--mfg)]">
          <span className="min-w-0 flex-1 truncate ct-mono">{detail}</span>
          {action}
        </div>
      )}
    </div>
  )
}

/** What starts each workflow by itself or from another app, in a sentence each */
function triggersOf(workflows: Workflow[]) {
  const names = new Map(workflows.map((w) => [w.id, w.name]))
  const WHEN = { passed: 'passes', failed: 'fails', ended: 'passes or fails' } as const
  return workflows.flatMap((w) => [
    ...(w.offerInTracket ? [{ index: null, off: false, when: 'Started on a ticket from Tracket', src: 'Tracket', w }] : []),
    ...(w.forRequests ? [{ index: null, off: false, when: 'Asked for in a request', src: 'Tracket', w }] : []),
    ...(w.offerForPullRequests ? [{ index: null, off: false, when: 'A review or a fix is asked on a pull request', src: 'LeafDiff', w }] : []),
    // Sprocket's own: each can be turned off, by its place in the workflow's triggers
    ...w.triggers.map((t, index) => ({
      index,
      off: !!t.off,
      ...(t.schedule != null
        ? { when: `On a schedule: ${t.schedule}`, src: 'Sprocket', w }
        : t.after != null
          ? { when: `After ${names.get(t.after) ?? t.after} ${WHEN[t.when ?? 'passed']}`, src: 'Sprocket', w }
          : { when: 'A call to its webhook', src: 'the local API', w }),
    })),
  ])
}

/**
 * The V3 canvas's Connect: the apps that send work to Sprocket and the MCP servers its agents may use, beside what
 * starts each workflow and the local API that Tracket and LeafDiff call.
 */
export function IntegrationsView() {
  const status = useStatus().data
  const mcp = useMcpServers().data
  const workflows = useWorkflows().data?.workflows ?? []
  const { calls, lastOk, connected } = useTracketConnection()
  const go = useNav((s) => s.go)
  const triggers = triggersOf(workflows)
  const queryClient = useQueryClient()
  const flip = useMutation({
    mutationFn: ({ workflow, index, on }: { workflow: string; index: number; on: boolean }) => api.setTriggerOn(workflow, index, on),
    onSettled: () => queryClient.invalidateQueries({ queryKey: ['workflows'] }),
  })
  const usersOf = (name: string) => [...new Set(workflows.flatMap((w) => w.agents.filter((a) => a.mcp.includes(name)).map((a) => a.id)))]

  return (
    <div className="grid min-h-full grid-cols-1 items-start gap-3.5 lg:grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)]">
      <section aria-label="Connected apps" className="flex flex-col gap-4 rounded-[22px] bg-[var(--panel)] p-5">
        <div className="flex flex-wrap items-baseline gap-2.5">
          <h1 className="text-base font-semibold">Connect</h1>
          <span className="text-xs text-[var(--mfg)]">Apps that send work to Sprocket, and tools the agents may use</span>
        </div>
        <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3">
          <AppCard
            name="Tracket"
            state={<Pill state={connected ? 'passed' : 'pending'} label={connected ? 'Connected' : 'No call yet'} />}
            what="Starts runs from tickets and approves steps. LeafDiff asks for reviews and fixes the same way."
            detail={lastOk ? `last call ${when(new Date(lastOk.at).toISOString())}` : 'enter the address and token in its settings'}
            action={status?.apiAddress ? <CopyToken /> : undefined}
          />
        </div>

        <div className="flex flex-col gap-1">
          <h2 className="text-[13px] font-semibold text-[var(--mfg)]">Tools for agents</h2>
          <span className="text-xs text-[var(--mfg)]">
            {mcp?.seenAt
              ? `The MCP servers of your Claude Code, as the latest agent session saw them, ${when(mcp.seenAt)}. An agent type uses only those it lists.`
              : 'Listed once an agent has run.'}
          </span>
        </div>
        {!!mcp?.servers.length && (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(260px,1fr))] gap-3">
            {mcp.servers.map((s) => {
              const users = usersOf(s.name)
              return (
                <AppCard
                  key={s.name}
                  name={s.name}
                  mono
                  state={<Pill state={mcpState(s.status)} label={s.status} />}
                  what={users.length ? `Used by ${users.join(', ')}` : 'No agent type uses it.'}
                  detail={s.source === 'claudeai' ? 'a claude.ai connector of your account' : `Claude Code settings (${s.source ?? 'unknown'})`}
                />
              )
            })}
          </div>
        )}
      </section>

      <div className="flex flex-col gap-3.5">
        <section aria-label="Triggers" className="flex flex-col gap-2.5 rounded-[22px] bg-[var(--panel)] p-5">
          <div className="flex items-center gap-2.5">
            <h2 className="flex-1 text-[13px] font-semibold text-[var(--mfg)]">Triggers</h2>
            <button type="button" className="ct-btn ct-btn-sm ct-btn-ghost" onClick={() => go('workflows')}>
              Edit in Workflows
            </button>
          </div>
          {triggers.length === 0 && <p className="text-[13px] text-[var(--mfg)]">No workflow starts by itself: each starts by hand.</p>}
          {triggers.map((t, i) => (
            <div key={i} className="flex items-center gap-3 rounded-xl bg-[var(--raise)] p-3">
              <button type="button" className={cn('flex min-w-0 flex-1 flex-col gap-0.5 text-left', t.off && 'opacity-60')} onClick={() => go('workflows')}>
                <span className="text-[13px] font-semibold">{t.when}</span>
                <span className="text-xs text-[var(--mfg)]">
                  {t.off ? 'off · ' : ''}start {t.w.name} · from {t.src}
                </span>
              </button>
              {/* Tracket's and LeafDiff's ways in are the workflow's own settings: changed in its editor */}
              {t.index !== null && (
                <Switch
                  label={`${t.when}, start ${t.w.name}`}
                  checked={!t.off}
                  disabled={flip.isPending}
                  onChange={(on) => flip.mutate({ workflow: t.w.id, index: t.index!, on })}
                />
              )}
            </div>
          ))}
          {flip.error && <p className="text-xs text-[var(--t-f)]">{(flip.error as unknown as AppError).message}</p>}
        </section>

        <section aria-label="Local API" className="flex flex-col gap-3 rounded-[22px] bg-[var(--panel)] p-5">
          <h2 className="text-[13px] font-semibold text-[var(--mfg)]">Local API</h2>
          <div className="flex items-center gap-2.5 rounded-xl bg-[var(--raise)] px-3.5 py-3 text-[13px]">
            <Bead state={status?.apiAddress ? 'passed' : 'failed'} size={8} />
            <span className="min-w-0 flex-1 truncate text-xs ct-mono">{status?.apiAddress ? `http://${status.apiAddress}` : (status?.apiError ?? 'Not running')}</span>
            <span className="text-[var(--mfg)]">{status?.apiAddress ? 'listening' : 'stopped'}</span>
          </div>
          <p className="text-[13px] leading-normal text-[var(--mfg)]">
            Tracket and LeafDiff look for Sprocket here, with the token. Only this computer can reach it, and the token is kept in Windows Credential
            Manager on both sides.
          </p>
          <span className="text-xs font-semibold text-[var(--mfg)]">Recent calls</span>
          {calls.length === 0 ? (
            <p className="text-[13px] text-[var(--mfg)]">None since Sprocket started.</p>
          ) : (
            <ol className="flex flex-col gap-1.5">
              {calls.map((c, i) => (
                <li key={i} className="flex items-center gap-3 text-[13px]">
                  <span className="w-11 text-xs text-[var(--mfg)] ct-mono">{when(new Date(c.at).toISOString())}</span>
                  <span className="min-w-0 flex-1 truncate text-xs ct-mono">
                    {c.method} {c.path}
                  </span>
                  <Pill state={c.status >= 400 ? 'failed' : 'passed'} label={String(c.status)} />
                </li>
              ))}
            </ol>
          )}
        </section>
      </div>
    </div>
  )
}
