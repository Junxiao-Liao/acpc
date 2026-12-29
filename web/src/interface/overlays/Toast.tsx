import { Toast as BaseToast } from '@base-ui/react/toast'
import { X } from 'lucide-react'
import { type ReactNode, useCallback } from 'react'

import { STRINGS } from '../../strings'
import { IconButton } from '../actions/IconButton'
import { classNames } from '../classNames'
import { LONG_TEXT } from '../feedback/longText'
import { POPUP_SURFACE } from './popupStyles'

const TOAST_MS = 5000
const UNTIL_CLOSED = 0
const MOST_AT_ONCE = 100

export type ShowMessage = (message: string, type?: 'info' | 'error') => () => void

function ToastList() {
  const { toasts } = BaseToast.useToastManager()
  return toasts.map((toast) => (
    <BaseToast.Root
      key={toast.id}
      toast={toast}
      swipeDirection={['up', 'right']}
      className={classNames(
        POPUP_SURFACE,
        'pointer-events-auto w-full transition-[opacity,translate] data-ending-style:opacity-0 data-starting-style:-translate-y-2 data-starting-style:opacity-0',
      )}
    >
      <BaseToast.Content className="flex items-center gap-2 py-1.5 pr-1.5 pl-4">
        <BaseToast.Title
          className={classNames(
            LONG_TEXT,
            'min-w-0 flex-1 py-1',
            toast.type === 'error' ? 'font-bold text-danger' : 'font-medium',
          )}
        />
        <BaseToast.Close
          render={<IconButton size="small" icon={X} label={STRINGS.common.actions.close} />}
        />
      </BaseToast.Content>
    </BaseToast.Root>
  ))
}

export function ToastProvider({ children }: { children: ReactNode }) {
  return (
    <BaseToast.Provider timeout={TOAST_MS} limit={MOST_AT_ONCE}>
      {children}
      <BaseToast.Portal>
        <BaseToast.Viewport className="pointer-events-none fixed inset-x-0 top-12 z-50 mx-auto flex max-h-[calc(100dvh-3rem)] max-w-104 flex-col gap-2 overflow-y-auto p-4">
          <ToastList />
        </BaseToast.Viewport>
      </BaseToast.Portal>
    </BaseToast.Provider>
  )
}

export function useToast(): ShowMessage {
  const { add, close } = BaseToast.useToastManager()
  return useCallback(
    (message, type = 'info') => {
      const timeout = type === 'error' ? UNTIL_CLOSED : TOAST_MS
      const id = add({ id: message, title: message, type, timeout })
      return () => close(id)
    },
    [add, close],
  )
}
