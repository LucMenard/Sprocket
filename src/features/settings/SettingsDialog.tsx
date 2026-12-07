import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { openUrl } from '@tauri-apps/plugin-opener'
import { X } from 'lucide-react'
import { useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from 'react'
import { Switch } from '@/components/Switch'
import { canUpdate, useRunsGoing, useUpdates } from '@/features/update/updateStore'
import { api, type AppError, type CoreSettings } from '@/lib/api'
import type { SettingsCategory } from '@/lib/dialogs'
import { useStatus } from '@/lib/queries'
import { setThemePreference, useThemePreference, type ThemePreference } from '@/lib/theme'
import { cn } from '@/lib/utils'

const REPO_URL = 'https://github.com/LucMenard/Sprocket'

const CATEGORIES: { id: SettingsCategory; label: string; what: string }[] = [
  { id: 'general', label: 'General', what: 'How Sprocket runs on this computer.' },
  { id: 'appearance', label: 'Appearance', what: 'How Sprocket looks on this computer.' },
  { id: 'notifications', label: 'Notifications', what: 'When Sprocket asks for your attention.' },
  { id: 'agents', label: 'Agents', what: 'Limits for every run. Each agent type can set its own, lower ones.' },
  {
    id: 'local-api',
    label: 'Local API',
    what: 'Tracket and LeafDiff find Sprocket here. When Sprocket refuses one, it hides its Sprocket features.',
  },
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

/** The settings the core keeps, changed one at a time; the switch moves at once and comes back if saving fails */
function useCoreSettings() {
  const queryClient = useQueryClient()
  const query = useQuery({ queryKey: ['settings'], queryFn: api.settings })
  const save = useMutation<CoreSettings, AppError, Partial<CoreSettings>, CoreSettings | undefined>({
    mutationFn: (change) => api.setSettings({ ...query.data!, ...change }),
    onMutate: (change) => {
      const before = queryClient.getQueryData<CoreSettings>(['settings'])
      if (before) queryClient.setQueryData(['settings'], { ...before, ...change })
      return before
    },
    onError: (_e, _change, before) => queryClient.setQueryData(['settings'], before),
    onSuccess: (saved) => queryClient.setQueryData(['settings'], saved),
  })
  return { settings: query.data, error: (query.error as AppError | null)?.message ?? save.error?.message, set: save.mutate }
}

function SettingSwitch({ label, hint, checked, onChange }: { label: string; hint: string; checked: boolean | undefined; onChange: (on: boolean) => void }) {
  return (
    <Row label={label} hint={hint}>
      <Switch label={label} checked={!!checked} disabled={checked === undefined} onChange={onChange} />
    </Row>
  )
}

function GeneralSettings() {
  const { settings, error, set } = useCoreSettings()
  const queryClient = useQueryClient()
  const autostart = useQuery({ queryKey: ['autostart'], queryFn: api.autostart })
  const flip = useMutation<boolean, AppError, boolean>({
    mutationFn: api.setAutostart,
    onSuccess: (on) => queryClient.setQueryData(['autostart'], on),
  })
  return (
    <>
      <SettingSwitch label="Start with Windows" hint="Sprocket waits in the tray for work" checked={flip.isPending ? flip.variables : autostart.data} onChange={(on) => flip.mutate(on)} />
      <SettingSwitch
        label="Keep running when the window is closed"
        hint={settings?.keepRunning === false ? 'Closing the window quits Sprocket, and stops its runs' : 'Runs continue in the background'}
        checked={settings?.keepRunning}
        onChange={(keepRunning) => set({ keepRunning })}
      />
      {(error ?? flip.error?.message) && <p className="text-xs text-[var(--t-f)]">{error ?? flip.error?.message}</p>}
    </>
  )
}

function NotificationSettings() {
  const { settings, error, set } = useCoreSettings()
  return (
    <>
      <SettingSwitch label="A run needs your approval" hint="Windows notification, and a badge on Runs" checked={settings?.notifyWaiting} onChange={(notifyWaiting) => set({ notifyWaiting })} />
      <SettingSwitch label="A run failed" hint="Windows notification" checked={settings?.notifyFailed} onChange={(notifyFailed) => set({ notifyFailed })} />
      <SettingSwitch label="A run finished" hint="Quiet by default" checked={settings?.notifyPassed} onChange={(notifyPassed) => set({ notifyPassed })} />
      {error && <p className="text-xs text-[var(--t-f)]">{error}</p>}
    </>
  )
}

function AgentSettings() {
  const { settings, error, set } = useCoreSettings()
  const saved = settings?.runBudgetUsd == null ? '' : String(settings.runBudgetUsd)
  const [text, setText] = useState<string | null>(null)
  const shown = text ?? saved
  const commit = () => {
    if (text === null) return
    const value = text.trim() === '' ? null : Number(text)
    setText(null)
    if (value !== null && !(value > 0)) return
    if (value !== (settings?.runBudgetUsd ?? null)) set({ runBudgetUsd: value })
  }
  return (
    <>
      <Row label="Budget per run" hint={saved ? 'A run stops when it reaches this amount' : 'None: each agent type stops at its own limit'}>
        <span className="flex items-center gap-1.5">
          <span className="text-[13px] text-[var(--mfg)]">$</span>
          <input
            className="ct-input w-24"
            type="number"
            min={0.5}
            step={0.5}
            placeholder="No limit"
            aria-label="Budget per run, in dollars"
            value={shown}
            disabled={!settings}
            onChange={(e) => setText(e.target.value)}
            onBlur={commit}
            onKeyDown={(e) => e.key === 'Enter' && commit()}
          />
        </span>
      </Row>
      {error && <p className="text-xs text-[var(--t-f)]">{error}</p>}
    </>
  )
}

function LocalApiSettings() {
  const { settings, error, set } = useCoreSettings()
  const address = useStatus().data?.apiAddress
  return (
    <>
      <Row label="Address" hint="Only this computer can connect">
        <span className="text-[13px] ct-mono">{address ?? 'Not listening'}</span>
      </Row>
      <SettingSwitch label="Allow Tracket" hint="Ticket events, drops and ticket drafting" checked={settings?.allowTracket} onChange={(allowTracket) => set({ allowTracket })} />
      <SettingSwitch label="Allow LeafDiff" hint="Reviews and fixes on pull requests" checked={settings?.allowLeafDiff} onChange={(allowLeafDiff) => set({ allowLeafDiff })} />
      {error && <p className="text-xs text-[var(--t-f)]">{error}</p>}
    </>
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
          {category === 'general' && <GeneralSettings />}
          {category === 'appearance' && <AppearanceSettings />}
          {category === 'notifications' && <NotificationSettings />}
          {category === 'agents' && <AgentSettings />}
          {category === 'local-api' && <LocalApiSettings />}
          {category === 'updates' && <UpdateSettings />}
          {category === 'data' && <DataSettings />}
          {category === 'shortcuts' && <ShortcutSettings />}
          {category === 'about' && <AboutSettings />}
        </div>
      </div>
    </div>
  )
}
