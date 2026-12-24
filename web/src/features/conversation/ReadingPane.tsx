import type { ReactNode, RefObject } from 'react'
import { useEffect, useRef } from 'react'

import { STRINGS } from '../../strings'

export function MoreMenu({
  children,
  label = STRINGS.common.actions.more,
}: {
  children: ReactNode
  label?: string
}) {
  const ref = useRef<HTMLDetailsElement>(null)
  const panelRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    const keydown = (event: KeyboardEvent) => {
      const details = ref.current
      if (event.key === 'Escape' && details?.open === true) {
        details.open = false
        details.querySelector('summary')?.focus()
      }
    }
    const pointer = (event: PointerEvent) => {
      const details = ref.current
      if (details?.open === true && event.target instanceof Node && !details.contains(event.target))
        details.open = false
    }
    const panel = panelRef.current
    const click = (event: MouseEvent) => {
      if (!(event.target instanceof HTMLElement)) return
      const button = event.target.closest('button')
      if (
        button !== null &&
        event.target.closest('[data-menu-keep]') === null &&
        ref.current !== null
      )
        ref.current.open = false
    }
    document.addEventListener('keydown', keydown)
    document.addEventListener('pointerdown', pointer)
    panel?.addEventListener('click', click)
    return () => {
      document.removeEventListener('keydown', keydown)
      document.removeEventListener('pointerdown', pointer)
      panel?.removeEventListener('click', click)
    }
  }, [])
  return (
    <details ref={ref} className="desk-more">
      <summary>{label}</summary>
      <div ref={panelRef} className="desk-more-panel">
        {children}
      </div>
    </details>
  )
}

export function ReadingPane({
  title,
  label,
  attention,
  actions,
  children,
  inspector,
  footer,
  scrollRef,
  onScroll,
}: {
  title: string
  label: string
  attention?: ReactNode
  actions?: ReactNode
  children: ReactNode
  inspector?: ReactNode
  footer?: ReactNode
  scrollRef?: RefObject<HTMLDivElement | null>
  onScroll?: () => void
}) {
  return (
    <section className="reading-pane" aria-label={STRINGS.chat.conversation.conversation}>
      <header className="desk-toolbar">
        <div className="desk-title-group">
          <h1>{title}</h1>
          <span className="destination-label">{label}</span>
          {attention}
        </div>
        <div className="desk-actions">
          {actions !== undefined && <MoreMenu>{actions}</MoreMenu>}
        </div>
      </header>
      <div className="desk-body">
        <div className="transcript-scroll" ref={scrollRef} onScroll={onScroll}>
          <div className="reading-column">{children}</div>
        </div>
        {inspector !== undefined && <aside className="desk-inspector">{inspector}</aside>}
      </div>
      {footer}
    </section>
  )
}
