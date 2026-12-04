import { cn } from '@/lib/utils'

/** An on/off switch, as the V3 canvas draws it */
export function Switch({ label, checked, onChange, disabled }: { label: string; checked: boolean; onChange: (on: boolean) => void; disabled?: boolean }) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={cn('relative h-6 w-10 flex-none rounded-full transition-colors disabled:opacity-50', checked ? 'bg-[var(--t-d)]' : 'bg-[var(--seg)]')}
    >
      <span className={cn('absolute top-0.5 size-5 rounded-full bg-white shadow transition-[left]', checked ? 'left-[18px]' : 'left-0.5')} />
    </button>
  )
}
