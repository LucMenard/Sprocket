import { ResizableHandle } from '@/components/ui/resizable'

/**
 * The gap between two panels on the ground, which drags to resize them; a grip shows while it is hovered or focused.
 * Vertical: a gap across, between panels stacked one above the other.
 */
export function PanelGap({ vertical }: { vertical?: boolean } = {}) {
  if (vertical)
    return (
      <ResizableHandle className="group w-full flex-none bg-transparent focus-visible:ring-0 aria-[orientation=horizontal]:h-3.5 aria-[orientation=horizontal]:after:h-3.5">
        <span aria-hidden className="h-1 w-10 rounded-full bg-[var(--seg)] opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:bg-[var(--m2)] group-focus-visible:opacity-100" />
      </ResizableHandle>
    )
  return (
    <ResizableHandle className="group w-3.5 flex-none bg-transparent after:w-3.5 focus-visible:ring-0">
      <span
        aria-hidden
        className="h-10 w-1 rounded-full bg-[var(--seg)] opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:bg-[var(--m2)] group-focus-visible:opacity-100"
      />
    </ResizableHandle>
  )
}
