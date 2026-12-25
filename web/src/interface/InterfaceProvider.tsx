import { CSPProvider } from '@base-ui/react/csp-provider'
import { Tooltip } from '@base-ui/react/tooltip'
import { type ReactNode, useEffect } from 'react'

import { watchLastKey } from './focus'
import { ToastProvider } from './overlays/Toast'

const TOOLTIP_DELAY_MS = 500

export function InterfaceProvider({ children }: { children: ReactNode }) {
  useEffect(watchLastKey, [])
  return (
    <CSPProvider disableStyleElements>
      <Tooltip.Provider delay={TOOLTIP_DELAY_MS}>
        <ToastProvider>{children}</ToastProvider>
      </Tooltip.Provider>
    </CSPProvider>
  )
}
