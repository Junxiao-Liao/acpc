import { ChevronDown, X } from 'lucide-react'
import { type ReactNode, type RefObject, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { Icon } from '../../interface/Icon'
import { Drawer } from '../../interface/overlays/Drawer'
import { Menu } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import { ReplyToSelection } from '../quotes/ReplyToSelection'
import { useFrame } from './frameContext'
import { mostPanelWidth, PANEL_WIDTH, PanelResizer, panelWidthWithin } from './PanelResizer'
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
  footer,
  scroll,
  jump,
  onClose,
  children,
}: {
  title: string
  menu?: ReactNode
  detail?: ReactNode
  actions?: ReactNode
  footer?: ReactNode
  scroll?: { areaRef: RefObject<HTMLDivElement | null>; onScroll: () => void }
  jump?: ReactNode
  onClose: () => void
  children: ReactNode
}) {
  const ownBody = useRef<HTMLDivElement>(null)
  const body = scroll?.areaRef ?? ownBody
  const covers = useMediaQuery(NO_ROOM_FOR_PANEL)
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
      <div className="relative flex min-h-0 flex-1 flex-col">
        <div
          ref={body}
          onScroll={scroll?.onScroll}
          className="relative min-h-0 flex-1 overflow-y-auto"
        >
          {children}
          <ReplyToSelection area={body} onReply={covers ? onClose : undefined} />
        </div>
        {jump}
      </div>
      {footer !== undefined && (
        <footer className="shrink-0 px-3 pt-2 pb-[max(0.75rem,env(safe-area-inset-bottom))]">
          {footer}
        </footer>
      )}
    </>
  )
}

function useMostWidth(panel: RefObject<HTMLElement | null>, overlay: boolean): number {
  const [most, setMost] = useState(Number.POSITIVE_INFINITY)
  useLayoutEffect(() => {
    const place = panel.current?.parentElement
    if (overlay || place === null || place === undefined) return
    const measure = () => setMost(mostPanelWidth(place.clientWidth))
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(place)
    return () => observer.disconnect()
  }, [panel, overlay])
  return most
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
  const [wanted, setWanted] = useState(() => rememberedPanelWidth() ?? PANEL_WIDTH.usual)
  const most = useMostWidth(panel, overlay)
  const width = panelWidthWithin(wanted, most)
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
      className="window-column relative flex shrink-0 flex-col bg-canvas outline-none"
    >
      <PanelResizer width={width} most={most} onChange={setWanted} onEnd={rememberPanelWidth} />
      {children}
    </aside>
  )
}
