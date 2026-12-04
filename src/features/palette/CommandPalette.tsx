import { Search } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { Bead, runTitle } from '@/features/runs/look'
import { useRuns } from '@/features/runs/useRuns'
import { useRunSelection, type RunFilter } from '@/features/runs/useRunSelection'
import { canUpdate, useUpdates } from '@/features/update/updateStore'
import { useWorkflows } from '@/features/workflows/useWorkflows'
import type { RunState } from '@/lib/api'
import { useDialogs } from '@/lib/dialogs'
import { useNav, type ViewId } from '@/lib/nav'
import { getThemePreference, setThemePreference } from '@/lib/theme'
import { cn } from '@/lib/utils'

interface Command {
  id: string
  label: string
  hint?: string
  state?: RunState
  run: () => void
}

/** Goes to a screen; with a lane, to the Runs board narrowed to it */
function goTo(view: ViewId, lane?: RunFilter) {
  if (lane) {
    useRunSelection.getState().setFilter(lane)
    useRunSelection.getState().close()
  }
  useNav.getState().go(view)
}

/**
 * The V3 canvas's command palette (Ctrl K): start a workflow, go to a screen, open a run by what it works on, and the
 * app's own commands. Typing narrows the list; arrows and Enter pick.
 */
export function CommandPalette() {
  const setPalette = useDialogs((s) => s.setPalette)
  const openSettings = useDialogs((s) => s.openSettings)
  const workflows = useWorkflows().data?.workflows ?? []
  const runs = useRuns().data ?? []
  const { start, select } = useRunSelection()
  const check = useUpdates((s) => s.check)
  const [query, setQuery] = useState('')
  const [at, setAt] = useState(0)
  const list = useRef<HTMLDivElement>(null)
  const dark = document.documentElement.classList.contains('dark')
  const close = () => setPalette(false)
  const q = query.trim().toLowerCase()
  const match = (text: string) => !q || text.toLowerCase().includes(q)

  const groups: { label: string; items: Command[] }[] = [
    {
      label: 'Start a workflow',
      items: workflows.map((w) => ({
        id: `start-${w.id}`,
        label: `${w.name}…`,
        hint: 'workflow',
        run: () => {
          goTo('runs')
          start(w.id)
        },
      })),
    },
    {
      label: 'Go to',
      items: [
        { id: 'go-overview', label: 'Overview', hint: 'G then O', run: () => goTo('overview') },
        { id: 'go-needs', label: 'Runs that need you', hint: 'G then N', run: () => goTo('runs', 'needs') },
        { id: 'go-board', label: 'Run board', hint: 'G then B', run: () => goTo('runs', 'all') },
        { id: 'go-workflows', label: 'Workflow editor', hint: 'G then W', run: () => goTo('workflows') },
        { id: 'go-agents', label: 'Agents', hint: 'G then A', run: () => goTo('agents') },
        { id: 'go-connect', label: 'Connect', hint: 'G then C', run: () => goTo('integrations') },
      ],
    },
    {
      // Searched only: the latest runs whose title, workflow or number has what was typed
      label: 'Runs',
      items: q
        ? runs
            .filter((r) => match(`${runTitle(r)} ${r.workflowName} #${r.number} ${r.ticket?.key ?? ''}`))
            .slice(0, 6)
            .map((r) => ({
              id: `run-${r.id}`,
              label: runTitle(r),
              hint: `${r.workflowName} #${r.number}`,
              state: r.state,
              run: () => {
                select(r.id)
                goTo('runs')
              },
            }))
        : [],
    },
    {
      label: 'App',
      items: [
        { id: 'settings', label: 'Settings', hint: 'Ctrl ,', run: () => openSettings() },
        {
          id: 'theme',
          label: dark ? 'Switch to light theme' : 'Switch to dark theme',
          hint: getThemePreference() === 'system' ? 'now following Windows' : 'theme',
          run: () => setThemePreference(dark ? 'light' : 'dark'),
        },
        ...(canUpdate ? [{ id: 'update', label: 'Check for updates', hint: 'updates', run: () => (void check(true), openSettings('updates')) }] : []),
      ],
    },
  ]
    .map((g) => ({ ...g, items: g.label === 'Runs' ? g.items : g.items.filter((c) => match(c.label)) }))
    .filter((g) => g.items.length)
  const flat = groups.flatMap((g) => g.items)
  const current = Math.min(at, Math.max(flat.length - 1, 0))

  const pick = (c: Command | undefined) => {
    if (!c) return
    close()
    c.run()
  }

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' })
  }, [current])

  return (
    <div className="fade fixed inset-0 z-50 flex items-start justify-center bg-[var(--scrim)] px-4 pt-[12vh]" onMouseDown={(e) => e.target === e.currentTarget && close()}>
      <div role="dialog" aria-modal="true" aria-label="Command palette" className="pop flex max-h-[70vh] w-[600px] max-w-full flex-col rounded-[20px] bg-[var(--panel)] p-2.5 shadow-float">
        <div className="flex items-center gap-2.5 rounded-xl bg-[var(--raise)] px-3.5">
          <Search className="size-4 flex-none text-[var(--mfg)]" aria-hidden />
          <input
            autoFocus
            role="combobox"
            aria-expanded
            aria-controls="palette-list"
            aria-activedescendant={flat[current] ? `palette-${flat[current].id}` : undefined}
            aria-label="Command"
            placeholder="Type a command or search runs…"
            className="h-12 min-w-0 flex-1 bg-transparent text-[15px] outline-none"
            value={query}
            onChange={(e) => {
              setQuery(e.target.value)
              setAt(0)
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape') return (e.preventDefault(), close())
              if (e.key === 'ArrowDown') return (e.preventDefault(), setAt((current + 1) % Math.max(flat.length, 1)))
              if (e.key === 'ArrowUp') return (e.preventDefault(), setAt((current - 1 + flat.length) % Math.max(flat.length, 1)))
              if (e.key === 'Enter') return (e.preventDefault(), pick(flat[current]))
            }}
          />
          <kbd className="text-xs text-[var(--mfg)]">Esc</kbd>
        </div>
        <div ref={list} id="palette-list" role="listbox" aria-label="Commands" className="mt-1 overflow-y-auto">
          {groups.map((g) => (
            <div key={g.label} role="group" aria-label={g.label}>
              <div className="px-3 pt-3.5 pb-1.5 text-xs font-semibold text-[var(--mfg)]">{g.label}</div>
              {g.items.map((c) => {
                const on = flat[current]?.id === c.id
                return (
                  <div
                    key={c.id}
                    id={`palette-${c.id}`}
                    role="option"
                    aria-selected={on}
                    onMouseEnter={() => setAt(flat.indexOf(c))}
                    onClick={() => pick(c)}
                    className={cn('flex h-10 cursor-pointer items-center gap-2.5 rounded-[10px] px-3 text-sm', on && 'bg-[var(--hover)]')}
                  >
                    {c.state && <Bead state={c.state} size={8} />}
                    <span className="min-w-0 flex-1 truncate">{c.label}</span>
                    {c.hint && <span className="text-xs whitespace-nowrap text-[var(--mfg)]">{c.hint}</span>}
                  </div>
                )
              })}
            </div>
          ))}
          {flat.length === 0 && <p className="px-3 py-6 text-center text-[13px] text-[var(--mfg)]">Nothing matches.</p>}
        </div>
      </div>
    </div>
  )
}

/** Ctrl K, Ctrl , and "G then a letter" to go to a screen; not while typing in a field */
export function useShortcuts() {
  useEffect(() => {
    let g = 0
    const typing = (t: EventTarget | null) => t instanceof HTMLElement && (t.isContentEditable || ['INPUT', 'TEXTAREA', 'SELECT'].includes(t.tagName))
    const onKey = (e: KeyboardEvent) => {
      const dialogs = useDialogs.getState()
      const mod = e.ctrlKey || e.metaKey
      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        dialogs.setPalette(!dialogs.palette)
        return
      }
      if (mod && e.key === ',') {
        e.preventDefault()
        dialogs.openSettings()
        return
      }
      if (mod || e.altKey || typing(e.target) || dialogs.palette || dialogs.settings) return
      const key = e.key.toLowerCase()
      if (key === 'g') {
        g = Date.now()
        return
      }
      if (Date.now() - g > 1200) return
      g = 0
      const to: Record<string, () => void> = {
        o: () => goTo('overview'),
        n: () => goTo('runs', 'needs'),
        b: () => goTo('runs', 'all'),
        r: () => goTo('runs'),
        w: () => goTo('workflows'),
        a: () => goTo('agents'),
        c: () => goTo('integrations'),
      }
      if (to[key]) {
        e.preventDefault()
        to[key]()
      }
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [])
}
