import { PreviewCard as BasePreviewCard } from '@base-ui/react/preview-card'
import type { ReactElement, ReactNode } from 'react'

import { classNames } from '../classNames'
import { POPUP_MOTION, POPUP_SURFACE } from './popupStyles'

type PreviewHandle<Payload> = ReturnType<typeof BasePreviewCard.createHandle<Payload>>

export const createPreviewHandle = BasePreviewCard.createHandle

const OPEN_DELAY_MS = 150
const CLOSE_DELAY_MS = 150

export function PreviewTrigger<Payload>({
  handle,
  payload,
  trigger,
}: {
  handle: PreviewHandle<Payload>
  payload: Payload
  trigger: ReactElement
}) {
  return (
    <BasePreviewCard.Trigger
      handle={handle}
      payload={payload}
      delay={OPEN_DELAY_MS}
      closeDelay={CLOSE_DELAY_MS}
      render={trigger}
    />
  )
}

export function PreviewCard<Payload>({
  handle,
  children,
}: {
  handle: PreviewHandle<Payload>
  children: (payload: Payload) => ReactNode
}) {
  return (
    <BasePreviewCard.Root handle={handle}>
      {({ payload }) => (
        <BasePreviewCard.Portal>
          <BasePreviewCard.Positioner
            side="top"
            sideOffset={6}
            collisionPadding={8}
            className="z-50"
          >
            <BasePreviewCard.Popup
              className={classNames(
                POPUP_SURFACE,
                POPUP_MOTION,
                'max-h-(--available-height) w-88 max-w-(--available-width) overflow-y-auto p-3.5 touch:hidden',
              )}
            >
              {payload !== undefined && children(payload)}
            </BasePreviewCard.Popup>
          </BasePreviewCard.Positioner>
        </BasePreviewCard.Portal>
      )}
    </BasePreviewCard.Root>
  )
}
