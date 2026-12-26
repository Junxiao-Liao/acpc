import { Popover as BasePopover } from '@base-ui/react/popover'
import { type ReactElement, type ReactNode, useRef, useState } from 'react'

import { classNames } from '../classNames'
import { POPUP_MOTION, POPUP_SURFACE } from './popupStyles'

type Side = 'top' | 'bottom'

const sideOf = (popup: HTMLElement | null): Side | undefined => {
  const side = popup?.dataset.side
  return side === 'top' || side === 'bottom' ? side : undefined
}

export function Popover({
  trigger,
  label,
  side = 'bottom',
  align = 'start',
  open,
  onOpenChange,
  className,
  children,
}: {
  trigger: ReactElement
  label: string
  side?: Side
  align?: 'start' | 'center' | 'end'
  open?: boolean
  onOpenChange?: (open: boolean) => void
  className?: string
  children: ReactNode
}) {
  const popup = useRef<HTMLDivElement>(null)
  const [openedSide, setOpenedSide] = useState<Side>()
  return (
    <BasePopover.Root
      open={open}
      onOpenChange={onOpenChange}
      onOpenChangeComplete={(opened) => setOpenedSide(opened ? sideOf(popup.current) : undefined)}
    >
      <BasePopover.Trigger render={trigger} />
      <BasePopover.Portal>
        <BasePopover.Positioner
          side={openedSide ?? side}
          align={align}
          sideOffset={8}
          collisionPadding={8}
          collisionAvoidance={{ fallbackAxisSide: 'none' }}
          className="z-50"
        >
          <BasePopover.Popup
            ref={popup}
            aria-label={label}
            className={classNames(
              POPUP_SURFACE,
              POPUP_MOTION,
              'group/popover max-h-(--available-height) max-w-(--available-width) overflow-y-auto',
              className ?? 'w-80 p-3',
            )}
          >
            {children}
          </BasePopover.Popup>
        </BasePopover.Positioner>
      </BasePopover.Portal>
    </BasePopover.Root>
  )
}
