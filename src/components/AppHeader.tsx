import { getCurrentWindow } from '@tauri-apps/api/window'
import { Search } from 'lucide-react'
import { useEffect, useState, type ReactNode } from 'react'
import { useUpdates } from '@/features/update/updateStore'
import { inTauri } from '@/lib/api'
import { useDialogs } from '@/lib/dialogs'
import { useNav, type ViewId } from '@/lib/nav'
import { useStatus, useTracketConnection } from '@/lib/queries'
import { Logo } from './Logo'

const TABS: { id: ViewId; label: string }[] = [
  { id: 'overview', label: 'Overview' },
  { id: 'runs', label: 'Runs' },
  { id: 'workflows', label: 'Workflows' },
  { id: 'agents', label: 'Agents' },
  { id: 'integrations', label: 'Connect' },
]

/** Hovered: the canvas's hover tone. */
const ghost = 'hover:bg-[var(--hover)] hover:text-[var(--fg)]'

function WindowButton({ label, onClick, children }: { label: string; onClick: () => void; children: ReactNode }) {
  return (
    <button
      type="button"
      title={label}
      aria-label={label}
      onClick={onClick}
      className={`flex size-10 items-center justify-center rounded-xl text-[var(--mfg)] transition-colors ${label === 'Close' ? 'hover:bg-[var(--t-f)] hover:text-[var(--panel)]' : ghost}`}
    >
      {children}
    </button>
  )
}

/** The window's three buttons, at the bar's right end (in the app only). */
function WindowButtons() {
  const [maximized, setMaximized] = useState(false)
  useEffect(() => {
    if (!inTauri) return
    const win = getCurrentWindow()
    const sync = () => win.isMaximized().then(setMaximized).catch(() => {})
    void sync()
    const unlisten = win.onResized(sync)
    return () => void unlisten.then((off) => off())
  }, [])
  if (!inTauri) return null
  const win = getCurrentWindow()
  return (
    <div className="ml-1 flex h-10 items-center gap-0.5">
      <WindowButton label="Minimize" onClick={() => void win.minimize()}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden>
          <path d="M5 12h14" />
        </svg>
      </WindowButton>
      <WindowButton label={maximized ? 'Restore' : 'Maximize'} onClick={() => void win.toggleMaximize()}>
        <svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden>
          <path d="M3 3h18v18H3z" />
        </svg>
      </WindowButton>
      <WindowButton label="Close" onClick={() => void win.close()}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" aria-hidden>
          <path d="M6 6l12 12M18 6L6 18" />
        </svg>
      </WindowButton>
    </div>
  )
}

function Status() {
  const go = useNav((s) => s.go)
  const status = useStatus().data
  const { connected } = useTracketConnection()
  if (!status) return null
  const host = status.host
  const items: [string, string][] = [
    [
      host.state === 'ready' ? 'var(--t-d)' : host.state === 'starting' ? 'var(--t-w)' : 'var(--t-f)',
      host.state === 'ready' ? 'Agents ready' : host.state === 'starting' ? 'Agents starting' : 'Agents unavailable',
    ],
    [
      !status.apiAddress ? 'var(--t-f)' : connected ? 'var(--t-d)' : 'var(--t-n)',
      !status.apiAddress ? 'API not listening' : connected ? 'Tracket connected' : 'Tracket not seen yet',
    ],
  ]
  return (
    <button
      type="button"
      onClick={() => go('integrations')}
      title={`${items.map(([, text]) => text).join(' · ')}${host.state === 'failed' ? `: ${host.message}` : ''}. Open Connect`}
      className="hidden h-10 items-center gap-3 rounded-xl px-3 text-xs md:flex text-[var(--mfg)] transition-colors hover:bg-[var(--hover)] hover:text-[var(--fg)]"
    >
      {items.map(([color, text]) => (
        <span key={text} className="flex items-center gap-1.5">
          <span aria-hidden className="size-[7px] rounded-full" style={{ background: color }} />
          <span className="hidden whitespace-nowrap xl:inline">{text}</span>
        </span>
      ))}
    </button>
  )
}

/** Opens the command palette, which also searches runs (Ctrl K) */
function PaletteButton() {
  const setPalette = useDialogs((s) => s.setPalette)
  return (
    <button
      type="button"
      onClick={() => setPalette(true)}
      aria-label="Search runs, or start a workflow (Ctrl K)"
      title="Search runs, or start a workflow (Ctrl K)"
      className="flex h-10 w-10 flex-none items-center justify-center gap-2.5 overflow-hidden rounded-xl bg-[var(--raise)] text-left md:w-auto md:min-w-10 md:flex-[0_100_300px] md:justify-start md:px-3 text-[13px] text-[var(--mfg)] transition-colors hover:bg-[var(--hover)]"
    >
      <Search className="size-[15px] flex-none" aria-hidden />
      <span className="hidden min-w-0 flex-1 truncate md:block">Search runs, or start a workflow…</span>
      <kbd className="hidden text-xs whitespace-nowrap xl:inline">Ctrl K</kbd>
    </button>
  )
}

/** Opens Settings; a dot on it while a new version waits to be installed. */
function SettingsButton() {
  const openSettings = useDialogs((s) => s.openSettings)
  const pending = useUpdates((s) => s.status.kind === 'available')
  const label = pending ? 'Settings (an update is available)' : 'Settings'
  return (
    <>
      <button
        type="button"
        aria-label={label}
        title={label}
        onClick={() => openSettings(pending ? 'updates' : 'appearance')}
        className={`relative flex size-10 items-center justify-center rounded-xl text-[var(--mfg)] transition-colors ${ghost}`}
      >
        {/* The canvas's sliders */}
        <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M4 7h9M17 7h3M4 17h3M11 17h9" />
          <circle cx="15" cy="7" r="2" />
          <circle cx="9" cy="17" r="2" />
        </svg>
        {pending && <span aria-hidden className="absolute top-1.5 right-1.5 size-[7px] rounded-full" style={{ background: 'var(--lit)' }} />}
      </button>
    </>
  )
}

/**
 * The V3 canvas's floating bar, which is also the window's title bar (the window has no native one): the mark, the
 * screens, how the agents and Tracket stand, Settings, and the window's three buttons. It drags the window.
 */
export function AppHeader({ waiting, busy }: { waiting: number; busy: boolean }) {
  const { view, go } = useNav()
  return (
    <header
      data-tauri-drag-region
      className="flex min-h-14 min-w-0 flex-none items-center gap-x-2.5 rounded-[20px] bg-[var(--panel)] py-2 pr-2 pl-3.5 select-none lg:gap-x-[18px] lg:pr-2.5 lg:pl-[18px]"
    >
      <span data-tauri-drag-region className="flex flex-none items-center gap-2.5 text-[15px] font-semibold">
        <span className="pointer-events-none flex">
          <Logo busy={busy} />
        </span>
        <span data-tauri-drag-region className="hidden lg:inline">
          Sprocket
        </span>
      </span>
      <nav role="tablist" aria-label="Sprocket" className="flex min-w-0 gap-0.5 overflow-x-auto [scrollbar-width:none] md:shrink-0">
        {TABS.map((t) => {
          const on = t.id === view
          return (
            <button
              key={t.id}
              type="button"
              role="tab"
              aria-selected={on}
              onClick={() => go(t.id)}
              className={`flex h-[38px] flex-none items-center gap-1.5 rounded-xl px-2.5 lg:px-3.5 text-[13px] font-semibold transition-colors ${on ? 'bg-[var(--raise)] text-[var(--fg)]' : 'text-[var(--mfg)] hover:text-[var(--fg)]'}`}
            >
              {t.label}
              {t.id === 'overview' && waiting > 0 && (
                <span className="h-[18px] rounded-full px-1.5 text-[11px] leading-[18px] font-semibold" style={{ background: 'var(--t-w-bg)', color: 'var(--t-w)' }} aria-label={`${waiting} waiting on you`}>
                  {waiting}
                </span>
              )}
            </button>
          )
        })}
      </nav>
      <span data-tauri-drag-region className="min-w-4 flex-1 self-stretch" />
      <PaletteButton />
      <div className="flex flex-none items-center gap-1">
        <Status />
        <SettingsButton />
        <WindowButtons />
      </div>
    </header>
  )
}
