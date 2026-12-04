import { ResizableHandle } from '@/components/ui/resizable'

/** The gap between two panels on the ground, which drags to resize them; a grip shows while it is hovered or focused */
export function PanelGap() {
  return (
    <ResizableHandle className="group w-3.5 flex-none bg-transparent after:w-3.5 focus-visible:ring-0">
      <span
        aria-hidden
        className="h-10 w-1 rounded-full bg-[var(--seg)] opacity-0 transition-opacity group-hover:opacity-100 group-focus-visible:bg-[var(--m2)] group-focus-visible:opacity-100"
      />
    </ResizableHandle>
  )
}
