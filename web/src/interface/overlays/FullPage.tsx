import { Dialog as BaseDialog } from '@base-ui/react/dialog'
import type { ReactNode, RefObject } from 'react'

import { classNames } from '../classNames'

export function FullPage({
  label,
  onClose,
  className,
  focusAtFirst,
  children,
}: {
  label: string
  onClose: () => void
  className?: string
  focusAtFirst?: RefObject<HTMLElement | null>
  children: ReactNode
}) {
  return (
    <BaseDialog.Root open onOpenChange={(next) => !next && onClose()}>
      <BaseDialog.Portal>
        <BaseDialog.Popup
          aria-label={label}
          initialFocus={focusAtFirst}
          className={classNames(
            'fixed inset-0 z-20 flex flex-col bg-canvas outline-none transition-opacity data-ending-style:opacity-0 data-starting-style:opacity-0',
            className,
          )}
        >
          {children}
        </BaseDialog.Popup>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  )
}
