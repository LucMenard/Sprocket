import { cn } from "cn"
import * as ResizablePrimitive from "react-resizable-panels"
import { useDefaultLayout } from "react-resizable-panels"

type GroupProps = ResizablePrimitive.GroupProps & {
  /** Keeps the sizes you drag to, under this name, for the next time the group shows (in localStorage) */
  saveAs?: string
  /** With saveAs, when the group's panels change: the ids shown now, so each set keeps its own sizes */
  panelIds?: string[]
}

function ResizablePanelGroup({ saveAs, panelIds, ...props }: GroupProps) {
  return saveAs ? <SavedGroup saveAs={saveAs} panelIds={panelIds} {...props} /> : <Group {...props} />
}

function SavedGroup({ saveAs, panelIds, ...props }: GroupProps & { saveAs: string }) {
  // Only what you drag is kept: not the sizes a smaller window squeezes the panels to
  const { defaultLayout, onLayoutChanged } = useDefaultLayout({
    id: `sprocket-panels:${saveAs}`,
    panelIds,
    storage: localStorage,
    onlySaveAfterUserInteractions: true,
  })
  return <Group defaultLayout={defaultLayout} onLayoutChanged={onLayoutChanged} {...props} />
}

function Group({ className, ...props }: ResizablePrimitive.GroupProps) {
  return (
    <ResizablePrimitive.Group
      data-slot="resizable-panel-group"
      className={cn(
        "flex h-full w-full aria-[orientation=vertical]:flex-col",
        className
      )}
      {...props}
    />
  )
}

function ResizablePanel({ ...props }: ResizablePrimitive.PanelProps) {
  return <ResizablePrimitive.Panel data-slot="resizable-panel" {...props} />
}

function ResizableHandle({
  withHandle,
  className,
  children,
  ...props
}: ResizablePrimitive.SeparatorProps & {
  withHandle?: boolean
}) {
  return (
    <ResizablePrimitive.Separator
      data-slot="resizable-handle"
      className={cn(
        "relative flex w-px items-center justify-center bg-border ring-offset-background after:absolute after:inset-y-0 after:left-1/2 after:w-1 after:-translate-x-1/2 focus-visible:ring-1 focus-visible:ring-ring focus-visible:outline-hidden aria-[orientation=horizontal]:h-px aria-[orientation=horizontal]:w-full aria-[orientation=horizontal]:after:left-0 aria-[orientation=horizontal]:after:h-1 aria-[orientation=horizontal]:after:w-full aria-[orientation=horizontal]:after:translate-x-0 aria-[orientation=horizontal]:after:-translate-y-1/2 [&[aria-orientation=horizontal]>div]:rotate-90",
        className
      )}
      {...props}
    >
      {withHandle && (
        <div className="z-10 flex h-10 w-1.5 shrink-0 rounded-full bg-muted-foreground/40 transition-colors hover:bg-muted-foreground/70" />
      )}
      {children}
    </ResizablePrimitive.Separator>
  )
}

export { ResizableHandle, ResizablePanel, ResizablePanelGroup }
