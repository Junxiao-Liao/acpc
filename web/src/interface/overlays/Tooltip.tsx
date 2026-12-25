import { Tooltip as BaseTooltip } from '@base-ui/react/tooltip'
import { type ReactElement, useState } from 'react'

import { movedByTab } from '../focus'

export function Tooltip({
  label,
  shortcut,
  side = 'bottom',
  children,
}: {
  label: string
  shortcut?: string
  side?: 'top' | 'bottom' | 'left' | 'right'
  children: ReactElement
}) {
  const [open, setOpen] = useState(false)
  const change = (next: boolean, details: BaseTooltip.Root.ChangeEventDetails) => {
    if (details.reason === 'trigger-focus' && next && !movedByTab()) return
    if (details.reason === 'escape-key') {
      details.cancel()
      details.allowPropagation()
    }
    setOpen(next)
  }
  return (
    <BaseTooltip.Root open={open} onOpenChange={change}>
      <BaseTooltip.Trigger render={children} />
      <BaseTooltip.Portal>
        <BaseTooltip.Positioner side={side} sideOffset={6} className="z-50">
          <BaseTooltip.Popup className="flex max-w-72 items-center gap-2 rounded-small bg-text px-2 py-1 text-note text-canvas transition-opacity data-ending-style:opacity-0 data-starting-style:opacity-0 touch:hidden">
            {label}
            {shortcut !== undefined && <span className="opacity-70">{shortcut}</span>}
          </BaseTooltip.Popup>
        </BaseTooltip.Positioner>
      </BaseTooltip.Portal>
    </BaseTooltip.Root>
  )
}
