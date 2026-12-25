import { ChevronDown, X } from 'lucide-react'
import { type ReactNode, useEffect, useRef, useState } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { Icon } from '../../interface/Icon'
import { Drawer } from '../../interface/overlays/Drawer'
import { Menu } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import { useFrame } from './frameContext'
import { PANEL_WIDTH, PanelResizer, panelWidthWithin } from './PanelResizer'
import { rememberedPanelWidth, rememberPanelWidth } from './rememberedLayout'
import { NO_ROOM_FOR_PANEL, useMediaQuery } from './useMediaQuery'
import { focusIsLost, useBackCloses, usePanelFocus } from './usePanelDismiss'

function PanelTitle({ title, menu }: { title: string; menu?: ReactNode }) {
  if (menu === undefined) return <h2 className="truncate font-medium">{title}</h2>
  return (
    <h2 className="flex font-medium">
      <Menu
        trigger={
          <button
            type="button"
            className="relative -ml-2 flex h-6 min-w-0 items-center gap-1 rounded-control px-2 transition-colors hover:bg-surface-hover data-popup-open:bg-surface-hover touch:after:absolute touch:after:inset-x-0 touch:after:-top-2 touch:after:-bottom-4"
          >
            <span className="truncate">{title}</span>
            <Icon icon={ChevronDown} className="text-text-tertiary" />
          </button>
        }
      >
        {menu}
      </Menu>
    </h2>
  )
}

export function PanelPage({
  title,
  menu,
  detail,
  actions,
  onClose,
  children,
}: {
  title: string
  menu?: ReactNode
  detail?: ReactNode
  actions?: ReactNode
  onClose: () => void
  children: ReactNode
}) {
  return (
    <>
      <header className="window-bar flex min-h-13 shrink-0 items-center gap-1 border-b border-border py-1.5">
        <div className="min-w-0 flex-1 pl-2">
          <PanelTitle title={title} menu={menu} />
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
      className="window-column relative flex max-w-[50%] shrink-0 flex-col bg-canvas outline-none"
    >
      <PanelResizer width={width} onChange={setWidth} onEnd={rememberPanelWidth} />
      {children}
    </aside>
  )
}
