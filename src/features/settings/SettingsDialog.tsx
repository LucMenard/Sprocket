import { openUrl } from '@tauri-apps/plugin-opener'
import { X } from 'lucide-react'
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { canUpdate, useRunsGoing, useUpdates } from '@/features/update/updateStore'
import { api } from '@/lib/api'
import type { SettingsCategory } from '@/lib/dialogs'
import { useStatus } from '@/lib/queries'
import { setThemePreference, useThemePreference, type ThemePreference } from '@/lib/theme'
import { cn } from '@/lib/utils'

const REPO_URL = 'https://github.com/LucMenard/Sprocket'

const CATEGORIES: { id: SettingsCategory; label: string; what: string }[] = [
  { id: 'appearance', label: 'Appearance', what: 'How Sprocket looks on this computer.' },
  { id: 'updates', label: 'Updates', what: 'New versions come from GitHub, and are installed only when you say so.' },
  { id: 'data', label: 'Data', what: 'What Sprocket keeps on this computer, and what leaves it.' },
  { id: 'shortcuts', label: 'Shortcuts', what: 'Everything is also in the command palette.' },
  { id: 'about', label: 'About', what: 'Runs Claude Code agents through workflows, for the tickets Tracket starts.' },
]

/** A setting on its tile: what it is and a line on what it does, then its control */
function Row({ label, hint, children }: { label: ReactNode; hint?: ReactNode; children?: ReactNode }) {
  return (
    <div className="flex items-center gap-3 rounded-xl bg-[var(--raise)] px-3.5 py-3">
      <div className="flex min-w-0 flex-1 flex-col gap-px">
        <span className="text-[13px] font-semibold">{label}</span>
        {hint && <span className="text-xs text-[var(--mfg)]">{hint}</span>}
      </div>
      {children}
    </div>
  )
}

/** An on/off switch, as on the canvas */
function Switch({ label, checked, onChange }: { label: string; checked: boolean; onChange: (on: boolean) => void }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={() => onChange(!checked)}
      className={cn('relative h-6 w-10 flex-none rounded-full transition-colors', checked ? 'bg-[var(--t-d)]' : 'bg-[var(--seg)]')}
    >
      <span className={cn('absolute top-0.5 size-5 rounded-full bg-white shadow transition-[left]', checked ? 'left-[18px]' : 'left-0.5')} />
    </button>
  )
}

/** One of a few choices, as a segmented control */
function Choice<T extends string>({ label, value, options, onChange }: { label: string; value: T; options: { id: T; label: string }[]; onChange: (v: T) => void }) {
  return (
    <div role="radiogroup" aria-label={label} className="flex gap-0.5 rounded-xl bg-[var(--panel)] p-[3px]">
      {options.map((o) => (
        <button
          key={o.id}
          type="button"
          role="radio"
          aria-checked={value === o.id}
          onClick={() => onChange(o.id)}
          className={cn('h-8 rounded-[9px] px-3 text-[13px] font-medium transition-colors', value === o.id ? 'bg-[var(--fg)] text-[var(--panel)]' : 'text-[var(--mfg)] hover:text-[var(--fg)]')}
        >
          {o.label}
        </button>
      ))}
    </div>
  )
}

const THEMES: { id: ThemePreference; label: string }[] = [
  { id: 'system', label: 'System' },
  { id: 'light', label: 'Light' },
  { id: 'dark', label: 'Dark' },
]

function AppearanceSettings() {
  const preference = useThemePreference()
  return (
    <Row label="Theme" hint={preference === 'system' ? 'Follows Windows' : 'Light or dark, whatever Windows uses'}>
      <Choice label="Theme" value={preference} options={THEMES} onChange={setThemePreference} />
    </Row>
  )
}

function UpdateSettings() {
  const version = useStatus().data?.version
  const status = useUpdates((s) => s.status)
  const auto = useUpdates((s) => s.auto)
  const setAuto = useUpdates((s) => s.setAuto)
  const check = useUpdates((s) => s.check)
  const install = useUpdates((s) => s.install)
  const going = useRunsGoing()
  const busy = status.kind === 'checking' || status.kind === 'installing'

  return (
    <>
      <Row
        label={`You have Sprocket ${version ?? ''}`}
        hint={
          status.kind === 'upToDate'
            ? 'You have the latest version.'
            : status.kind === 'installing'
              ? `Downloading… ${status.percent === null ? '' : `${status.percent}%`}`
              : !canUpdate
                ? "A development build doesn't update itself."
                : undefined
        }
      >
        <button type="button" className="ct-btn ct-btn-sm" disabled={busy || !canUpdate} onClick={() => void check(true)}>
          {status.kind === 'checking' ? 'Checking…' : 'Check for updates'}
        </button>
      </Row>
      {status.kind === 'error' && (
        <p className="text-[13px] text-[var(--t-f)]">
          {status.install ? 'The update failed' : "Couldn't check"}: {status.message}
        </p>
      )}
      {status.kind === 'available' && (
        <Row
          label={`Version ${status.update.version} is available`}
          hint={going > 0 ? `Installing it stops the ${going} run${going > 1 ? 's' : ''} going now; you can retry them after.` : undefined}
        >
          <button type="button" className="ct-btn ct-btn-sm ct-btn-ghost" onClick={() => void openUrl(`${REPO_URL}/releases/tag/v${status.update.version}`)}>
            What's new
          </button>
          <button type="button" className="ct-btn ct-btn-sm ct-btn-approve" onClick={() => void install()}>
            Install and restart
          </button>
        </Row>
      )}
      <Row label="Check for updates when Sprocket starts" hint="When a new version is found, a band under the header offers to install it.">
        <Switch label="Check for updates when Sprocket starts" checked={auto} onChange={setAuto} />
      </Row>
      <p className="text-xs leading-normal text-[var(--mfg)]">
        Checking asks github.com for the latest release, like opening its page would: GitHub sees your IP address, and nothing else is sent.
        Updates are verified against a signature before they are installed.
      </p>
    </>
  )
}

function DataSettings() {
  const dataDir = useStatus().data?.dataDir
  const [error, setError] = useState<string>()
  return (
    <>
      <Row
        label="Data on this computer"
        hint={
          <>
            Runs, their messages and the activity are in <code>sprocket.sqlite</code>; workflows and shared agent types are YAML files in the{' '}
            <code>workflows</code> and <code>agents</code> folders beside it. The API token is in the Windows Credential Manager.
          </>
        }
      >
        <button
          type="button"
          className="ct-btn ct-btn-sm"
          onClick={() => api.openDataDir().then(() => setError(undefined), (e: unknown) => setError(e instanceof Error ? e.message : String(e)))}
        >
          Open the folder
        </button>
      </Row>
      {dataDir && <p className="rounded-xl bg-[var(--raise)] px-3.5 py-2 text-xs break-all ct-mono">{dataDir}</p>}
      {error && <p className="text-xs text-[var(--t-f)]">{error}</p>}
      <span className="mt-2 text-[13px] font-semibold">What leaves this computer</span>
      <ul className="flex list-disc flex-col gap-1 pl-5 text-[13px] text-[var(--mfg)]">
        <li>Agents run with Claude Code: what a step asks, and the files they read, go to Anthropic as with any Claude Code session.</li>
        <li>MCP servers an agent type lists get what that agent sends them.</li>
        <li>Tracket reaches Sprocket on this computer only, with the token shown in Connect.</li>
        <li>Checking for updates asks github.com for the latest release.</li>
      </ul>
    </>
  )
}

/** The keys the app answers to; the same list the command palette shows */
export const SHORTCUTS: [string, string][] = [
  ['Command palette', 'Ctrl K'],
  ['Settings', 'Ctrl ,'],
  ['Overview', 'G then O'],
  ['Runs that need you', 'G then N'],
  ['Run board', 'G then B'],
  ['Workflows', 'G then W'],
  ['Agents', 'G then A'],
  ['Connect', 'G then C'],
  ['Undo and redo in the workflow editor', 'Ctrl Z, Ctrl Y'],
]

function ShortcutSettings() {
  return (
    <>
      {SHORTCUTS.map(([label, key]) => (
        <Row key={label} label={label}>
          <kbd className="rounded-lg bg-[var(--panel)] px-2.5 py-1 text-xs shadow-[inset_0_0_0_1px_var(--line)] ct-mono">{key}</kbd>
        </Row>
      ))}
    </>
  )
}

const LINKS = [
  { label: 'Source code', url: REPO_URL },
  { label: 'Releases', url: `${REPO_URL}/releases` },
  { label: 'Report a problem', url: `${REPO_URL}/issues/new` },
]

function AboutSettings() {
  const version = useStatus().data?.version
  return (
    <>
      <Row label={`Sprocket ${version ?? ''}`} hint="Runs Claude Code agents through workflows, for the tickets Tracket starts." />
      {LINKS.map(({ label, url }) => (
        <Row key={url} label={label} hint={url.replace('https://', '')}>
          <button type="button" className="ct-btn ct-btn-sm ct-btn-ghost" onClick={() => void openUrl(url)}>
            Open
          </button>
        </Row>
      ))}
    </>
  )
}

/** The settings, in categories listed on the left, as on the V3 canvas. */
export function SettingsDialog({ onClose, initial = 'appearance' }: { onClose: () => void; initial?: SettingsCategory }) {
  const [category, setCategory] = useState<SettingsCategory>(initial)
  const tabs = useRef<Record<string, HTMLButtonElement | null>>({})
  const current = CATEGORIES.find((c) => c.id === category)!

  useEffect(() => {
    const onKeyDown = (e: globalThis.KeyboardEvent) => e.key === 'Escape' && onClose()
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [onClose])

  // Up/Down move between categories, like any vertical list of tabs
  const onTabKeyDown = (e: KeyboardEvent, at: number) => {
    const step = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0
    if (!step) return
    e.preventDefault()
    const next = CATEGORIES[(at + step + CATEGORIES.length) % CATEGORIES.length]
    setCategory(next.id)
    tabs.current[next.id]?.focus()
  }

  return (
    <div className="fade fixed inset-0 z-50 flex items-start justify-center bg-[var(--scrim)] px-4 pt-[8vh]" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div
        role="dialog"
        aria-modal="true"
        aria-labelledby="settings-title"
        className="pop flex h-[min(620px,80vh)] w-full max-w-[780px] overflow-hidden rounded-[22px] bg-[var(--panel)] text-[var(--fg)] shadow-float"
      >
        <div role="tablist" aria-orientation="vertical" aria-label="Settings categories" className="flex w-[200px] flex-none flex-col gap-0.5 bg-[var(--ground)] p-3">
          <h2 id="settings-title" className="px-2.5 pt-2 pb-3 text-base font-semibold">
            Settings
          </h2>
          {CATEGORIES.map(({ id, label }, at) => (
            <button
              key={id}
              ref={(el) => {
                tabs.current[id] = el
              }}
              type="button"
              role="tab"
              id={`settings-tab-${id}`}
              aria-selected={category === id}
              aria-controls="settings-panel"
              tabIndex={category === id ? 0 : -1}
              onClick={() => setCategory(id)}
              onKeyDown={(e) => onTabKeyDown(e, at)}
              className={cn(
                'h-9 rounded-[10px] px-2.5 text-left text-[13px] font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-[var(--m2)]',
                category === id ? 'bg-[var(--panel)] text-[var(--fg)]' : 'text-[var(--mfg)] hover:bg-[var(--hover)]',
              )}
            >
              {label}
            </button>
          ))}
        </div>

        <div role="tabpanel" id="settings-panel" aria-labelledby={`settings-tab-${category}`} className="flex min-w-0 flex-1 flex-col gap-2.5 overflow-y-auto px-[22px] pt-5 pb-[22px]">
          <div className="flex items-center gap-2.5">
            <h3 className="flex-1 text-base font-semibold">{current.label}</h3>
            <button
              type="button"
              aria-label="Close settings"
              onClick={onClose}
              className="flex size-9 items-center justify-center rounded-[10px] text-[var(--mfg)] transition-colors hover:bg-[var(--hover)] hover:text-[var(--fg)]"
            >
              <X className="size-4" />
            </button>
          </div>
          <p className="mb-1 text-[13px] leading-normal text-[var(--mfg)]">{current.what}</p>
          {category === 'appearance' && <AppearanceSettings />}
          {category === 'updates' && <UpdateSettings />}
          {category === 'data' && <DataSettings />}
          {category === 'shortcuts' && <ShortcutSettings />}
          {category === 'about' && <AboutSettings />}
        </div>
      </div>
    </div>
  )
}
