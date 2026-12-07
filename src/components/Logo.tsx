const GEAR =
  'M27.35 13.58 L27.78 8.37 L36.22 8.37 L36.65 13.58 L41.74 15.68 L45.72 12.31 L51.69 18.28 L48.32 22.26 L50.42 27.35 L55.63 27.78 L55.63 36.22 L50.42 36.65 L48.32 41.74 L51.69 45.72 L45.72 51.69 L41.74 48.32 L36.65 50.42 L36.22 55.63 L27.78 55.63 L27.35 50.42 L22.26 48.32 L18.28 51.69 L12.31 45.72 L15.68 41.74 L13.58 36.65 L8.37 36.22 L8.37 27.78 L13.58 27.35 L15.68 22.26 L12.31 18.28 L18.28 12.31 L22.26 15.68 Z'

/**
 * The mark loading (the canvas's S2), centred in the space it is given: while the app starts and while a screen waits
 * for its first data. With reduced motion it is the mark at rest.
 */
export function Loading({ size = 56, label = 'Loading', className }: { size?: number; label?: string; className?: string }) {
  return (
    <div role="status" className={`m-auto flex items-center justify-center p-6 ${className ?? ''}`}>
      <svg width={size} height={size} viewBox="0 0 64 64" role="img" aria-label={label}>
        <rect x="0.5" y="0.5" width="63" height="63" rx="15" fill="#E15F28" />
        <path className="sk-ld-gear" pathLength={100} strokeDasharray="100" d={GEAR} fill="none" stroke="#FFF6EE" strokeWidth="3.2" strokeLinejoin="round" />
        <path className="sk-ld-edge" pathLength={100} strokeDasharray="100" d="M32 24 L24.5 38.5 H39.5 L32 24" fill="none" stroke="#FFF6EE" strokeWidth="2.4" strokeLinecap="round" />
        <circle className="sk-ld-n1" cx="32" cy="24" r="4.2" fill="#2B1A10" />
        <circle className="sk-ld-n2" cx="24.5" cy="38.5" r="4.2" fill="#FFF6EE" />
        <circle className="sk-ld-n3" cx="39.5" cy="38.5" r="4.2" fill="#FFF6EE" />
      </svg>
    </div>
  )
}

/**
 * The in-app mark of the V3 canvas: an orange tile, a gear, and three agents in a loop. The gear turns slowly; while
 * agents are at work (`busy`) it turns faster, the loop flows and the agents pulse one after the other. The app's own
 * icon is this mark at rest: public/logo.svg, and src-tauri/icons made from it with `npx tauri icon public/logo.svg`.
 */
export function Logo({ size = 28, busy = false }: { size?: number; busy?: boolean }) {
  return (
    <svg width={size} height={size} viewBox="0 0 64 64" aria-hidden className="flex-none">
      <rect x="0.5" y="0.5" width="63" height="63" rx="15" fill="#E15F28" />
      <path className="sk-gear" style={{ animationDuration: busy ? '6s' : '24s' }} d={GEAR} fill="none" stroke="#FFF6EE" strokeWidth="3.2" strokeLinejoin="round" />
      <path
        className={busy ? 'sk-flow' : undefined}
        style={busy ? { animationDuration: '0.9s' } : undefined}
        strokeDasharray={busy ? '3 3' : undefined}
        d="M32 24 L24.5 38.5 H39.5 L32 24"
        fill="none"
        stroke="#FFF6EE"
        strokeWidth="2.4"
        strokeLinecap="round"
      />
      {[
        [32, 24, '#2B1A10', '0s'],
        [24.5, 38.5, '#FFF6EE', '0.6s'],
        [39.5, 38.5, '#FFF6EE', '1.2s'],
      ].map(([cx, cy, fill, delay]) => (
        <circle
          key={`${cx}-${cy}`}
          className={busy ? 'sk-node' : undefined}
          style={busy ? { animationDuration: '1.8s', animationDelay: delay as string } : undefined}
          cx={cx}
          cy={cy}
          r="4.2"
          fill={fill as string}
        />
      ))}
    </svg>
  )
}
