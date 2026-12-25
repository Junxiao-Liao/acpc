import { type ReactNode, useCallback, useEffect, useMemo, useState } from 'react'

import { Drawer } from '../../interface/overlays/Drawer'
import { STRINGS } from '../../strings'
import { FrameContext } from './frameContext'
import { rememberSidebar, sidebarWasCollapsed } from './rememberedLayout'
import type { SidebarLayout } from './Sidebar'
import { NO_ROOM_FOR_SIDEBAR_AND_PANEL, PHONE, useMediaQuery } from './useMediaQuery'

export function AppFrame({
  address,
  sidebar,
  watchSidebarCommand,
  children,
}: {
  address: string
  watchSidebarCommand?: (onCommand: () => void) => () => void
  sidebar: (layout: SidebarLayout) => ReactNode
  children: ReactNode
}) {
  const phone = useMediaQuery(PHONE)
  const narrow = useMediaQuery(NO_ROOM_FOR_SIDEBAR_AND_PANEL)
  const [collapsed, setCollapsed] = useState(sidebarWasCollapsed)
  const [drawerAddress, setDrawerAddress] = useState<string | null>(null)
  const [panelOpen, setPanelOpen] = useState(false)
  const [openBesidePanel, setOpenBesidePanel] = useState(false)
  const yieldsToPanel = panelOpen && narrow
  const closeDrawer = () => setDrawerAddress(null)

  useEffect(() => {
    if (!yieldsToPanel) setOpenBesidePanel(false)
  }, [yieldsToPanel])

  const frame = useMemo(
    () => ({ phone, openNavigation: () => setDrawerAddress(address), setPanelOpen }),
    [phone, address],
  )

  const toggle = useCallback(() => {
    if (yieldsToPanel) {
      setOpenBesidePanel((open) => !open)
      return
    }
    setCollapsed(!collapsed)
    rememberSidebar(!collapsed)
  }, [yieldsToPanel, collapsed])

  useEffect(
    () =>
      watchSidebarCommand?.(() => {
        if (phone) setDrawerAddress((shown) => (shown === address ? null : address))
        else toggle()
      }),
    [watchSidebarCommand, phone, address, toggle],
  )

  return (
    <FrameContext value={frame}>
      <div className="flex h-dvh overflow-hidden bg-canvas">
        {phone ? (
          <Drawer
            open={drawerAddress === address}
            onClose={closeDrawer}
            side="left"
            label={STRINGS.frame.navigation}
            className="bg-sidebar"
          >
            {sidebar({ kind: 'drawer', close: closeDrawer })}
          </Drawer>
        ) : (
          sidebar({
            kind: (yieldsToPanel ? !openBesidePanel : collapsed) ? 'rail' : 'column',
            toggle,
          })
        )}
        <main className="window-column flex min-w-0 flex-1">{children}</main>
      </div>
    </FrameContext>
  )
}
