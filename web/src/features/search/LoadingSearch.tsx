import { Search } from 'lucide-react'
import { useLayoutEffect, useRef } from 'react'

import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import { BACKDROP } from '../../interface/overlays/popupStyles'
import { SEARCH_INPUT, SEARCH_LINE, SEARCH_SURFACE } from './searchStyles'

export function LoadingSearch({
  label,
  onTyped,
  onFocusTaken,
  onClose,
}: {
  label: string
  onTyped: (text: string) => void
  onFocusTaken: (from: Element | null) => void
  onClose: () => void
}) {
  const input = useRef<HTMLInputElement>(null)
  useLayoutEffect(() => {
    onFocusTaken(document.activeElement)
    input.current?.focus()
  }, [onFocusTaken])
  return (
    <>
      <div className={classNames(BACKDROP, 'z-40')} />
      <div className={SEARCH_SURFACE}>
        <div className={SEARCH_LINE}>
          <Icon icon={Search} size="medium" className="text-text-tertiary" />
          <input
            ref={input}
            aria-label={label}
            placeholder={label}
            className={SEARCH_INPUT}
            onChange={(event) => onTyped(event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key === 'Escape') onClose()
            }}
          />
        </div>
      </div>
    </>
  )
}
