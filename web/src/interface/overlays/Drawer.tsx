import { Drawer as BaseDrawer } from '@base-ui/react/drawer'
import type { ReactNode } from 'react'

import { classNames } from '../classNames'
import { BACKDROP } from './popupStyles'

const SIDES = {
  left: {
    swipe: 'left',
    viewport: 'justify-start',
    popup:
      '[--bar-after:0px] h-full w-[min(20rem,86vw)] transform-[translateX(var(--drawer-swipe-movement-x,0))] data-ending-style:-translate-x-full data-starting-style:-translate-x-full',
  },
  right: {
    swipe: 'right',
    viewport: 'justify-end',
    popup:
      '[--bar-before:0px] h-full w-full transform-[translateX(var(--drawer-swipe-movement-x,0))] data-ending-style:translate-x-full data-starting-style:translate-x-full sm:w-[28rem]',
  },
} as const

export function Drawer({
  open,
  onClose,
  side,
  label,
  className,
  children,
}: {
  open: boolean
  onClose: () => void
  side: keyof typeof SIDES
  label: string
  className?: string
  children: ReactNode
}) {
  const layout = SIDES[side]
  return (
    <BaseDrawer.Root
      open={open}
      onOpenChange={(next) => !next && onClose()}
      swipeDirection={layout.swipe}
    >
      <BaseDrawer.Portal>
        <BaseDrawer.Backdrop className={classNames(BACKDROP, 'z-30')} />
        <BaseDrawer.Viewport className={classNames('fixed inset-0 z-30 flex', layout.viewport)}>
          <BaseDrawer.Popup
            aria-label={label}
            className={classNames(
              'flex flex-col shadow-float outline-none transition-transform duration-200 data-swiping:duration-0',
              layout.popup,
              className ?? 'bg-canvas',
            )}
          >
            <BaseDrawer.Content className="flex min-h-0 flex-1 flex-col">
              {children}
            </BaseDrawer.Content>
          </BaseDrawer.Popup>
        </BaseDrawer.Viewport>
      </BaseDrawer.Portal>
    </BaseDrawer.Root>
  )
}
