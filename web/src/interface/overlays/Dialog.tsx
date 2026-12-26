import { Dialog as BaseDialog } from '@base-ui/react/dialog'
import { X } from 'lucide-react'
import { type ReactNode, useRef } from 'react'

import { STRINGS } from '../../strings'
import { IconButton } from '../actions/IconButton'
import { classNames } from '../classNames'
import { BACKDROP, POPUP_MOTION, POPUP_SURFACE } from './popupStyles'

const FIELD = 'input:not([type="file"]), textarea'
const FOOTER = 'dialog-footer'

function firstTarget(popup: HTMLElement | null, opened: string): HTMLElement | null {
  if (opened === 'touch') return popup
  const target = popup?.querySelector<HTMLElement>(FIELD)
  return target ?? popup?.querySelector<HTMLElement>(`[data-part="${FOOTER}"] button`) ?? popup
}

const WIDTHS = { small: 'max-w-md', medium: 'max-w-xl', large: 'max-w-3xl', picture: 'max-w-5xl' }

export function Dialog({
  open,
  onClose,
  title,
  description,
  width = 'small',
  footer,
  children,
}: {
  open: boolean
  onClose: () => void
  title: string
  description?: string
  width?: keyof typeof WIDTHS
  footer?: ReactNode
  children?: ReactNode
}) {
  const popup = useRef<HTMLDivElement>(null)
  return (
    <BaseDialog.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <BaseDialog.Portal>
        <BaseDialog.Backdrop className={classNames(BACKDROP, 'z-40')} />
        <BaseDialog.Viewport className="window-below-bar fixed inset-0 z-40 flex items-center justify-center p-4">
          <BaseDialog.Popup
            ref={popup}
            initialFocus={(opened) => firstTarget(popup.current, opened)}
            className={classNames(
              POPUP_SURFACE,
              POPUP_MOTION,
              'flex max-h-full w-full flex-col',
              WIDTHS[width],
            )}
          >
            <header className="flex items-start gap-3 px-5 pt-4 pb-1">
              <div className="min-w-0 flex-1 py-1">
                <BaseDialog.Title className="text-heading font-semibold">{title}</BaseDialog.Title>
                {description !== undefined && (
                  <BaseDialog.Description className="mt-1.5 text-text-secondary">
                    {description}
                  </BaseDialog.Description>
                )}
              </div>
              <BaseDialog.Close
                render={
                  <IconButton
                    icon={X}
                    label={STRINGS.common.actions.close}
                    className="-mr-2 touch:-mt-1.5 touch:-mr-3.25"
                  />
                }
              />
            </header>
            {children !== undefined && (
              <div className="min-h-0 flex-1 overflow-y-auto px-5 py-3">{children}</div>
            )}
            {footer !== undefined && (
              <footer
                data-part={FOOTER}
                className="flex flex-wrap justify-end gap-2 px-5 pt-2 pb-5"
              >
                {footer}
              </footer>
            )}
          </BaseDialog.Popup>
        </BaseDialog.Viewport>
      </BaseDialog.Portal>
    </BaseDialog.Root>
  )
}
