import { ArrowLeft, X } from 'lucide-react'
import { type ReactNode, useEffect, useRef, useState } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { Drawer } from '../../interface/overlays/Drawer'
import { STRINGS } from '../../strings'
import { useFrame } from './frameContext'
import { PANEL_WIDTH, PanelResizer, panelWidthWithin } from './PanelResizer'
import { rememberedPanelWidth, rememberPanelWidth } from './rememberedLayout'
import { NO_ROOM_FOR_PANEL, useMediaQuery } from './useMediaQuery'
import { focusIsLost, useBackCloses, usePanelFocus } from './usePanelDismiss'

export function PanelPage({
  title,
  detail,
  actions,
  onBack,
  onClose,
  children,
}: {
  title: string
  detail?: ReactNode
  actions?: ReactNode
  onBack?: { label: string; go: () => void }
  onClose: () => void
  children: ReactNode
}) {
  return (
    <>
      <header className="flex min-h-13 shrink-0 items-center gap-1 border-b border-border py-1.5 pr-2 pl-4">
        {onBack !== undefined && (
          <IconButton icon={ArrowLeft} label={onBack.label} onClick={onBack.go} className="-ml-2" />
        )}
        <div className="min-w-0 flex-1">
          <h2 className="truncate font-medium">{title}</h2>
          {detail !== undefined && (
            <div className="truncate text-meta text-text-tertiary">{detail}</div>
          )}
        </div>
        {actions}
        <IconButton icon={X} label={STRINGS.common.actions.close} onClick={onClose} />
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">{children}</div>
    </>
  )
}

export function SidePanel({
  label,
  onClose,
  children,
}: {
  label: string
  onClose: () => void
  children: ReactNode
}) {
  const overlay = useMediaQuery(NO_ROOM_FOR_PANEL)
  const { phone, setPanelOpen } = useFrame()
  const panel = useRef<HTMLElement>(null)
  const [width, setWidth] = useState(() =>
    panelWidthWithin(rememberedPanelWidth() ?? PANEL_WIDTH.usual),
  )
  useBackCloses(onClose, phone)
  usePanelFocus(panel, onClose, !overlay)
  useEffect(() => {
    if (label !== '' && focusIsLost()) panel.current?.focus()
  }, [label])
  useEffect(() => {
    setPanelOpen(true)
    return () => setPanelOpen(false)
  }, [setPanelOpen])

  if (overlay)
    return (
      <Drawer open onClose={onClose} side="right" label={label}>
        {children}
      </Drawer>
    )
  return (
    <aside
      ref={panel}
      aria-label={label}
      tabIndex={-1}
      style={{ width }}
      className="relative flex max-w-[50%] shrink-0 flex-col bg-canvas outline-none"
    >
      <PanelResizer width={width} onChange={setWidth} onEnd={rememberPanelWidth} />
      {children}
    </aside>
  )
}
