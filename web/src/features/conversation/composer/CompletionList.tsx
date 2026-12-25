import type { ReactNode } from 'react'

import { classNames } from '../../../interface/classNames'
import { POPUP_SURFACE } from '../../../interface/overlays/popupStyles'

export function CompletionList({
  listId,
  label,
  children,
}: {
  listId: string
  label: string
  children: ReactNode
}) {
  return (
    <div
      role="listbox"
      id={listId}
      aria-label={label}
      className={classNames(
        POPUP_SURFACE,
        'absolute inset-x-0 bottom-full z-20 mb-2 max-h-[min(22rem,45dvh)] overflow-y-auto overscroll-contain p-1.5',
      )}
    >
      {children}
    </div>
  )
}

export function CompletionOption({
  id,
  selected,
  onPoint,
  onChoose,
  children,
}: {
  id: string
  selected: boolean
  onPoint: () => void
  onChoose: () => void
  children: ReactNode
}) {
  return (
    <button
      type="button"
      id={id}
      role="option"
      aria-selected={selected}
      tabIndex={-1}
      ref={(element) => {
        if (selected) element?.scrollIntoView({ block: 'nearest' })
      }}
      className="flex min-h-9 w-full items-baseline gap-3 rounded-control px-2.5 py-2 text-left aria-selected:bg-surface-selected touch:min-h-11"
      onMouseMove={selected ? undefined : onPoint}
      onMouseDown={(event) => event.preventDefault()}
      onClick={onChoose}
    >
      {children}
    </button>
  )
}
