import { ArrowDown } from 'lucide-react'
import { type ReactNode, type RefObject, useState } from 'react'

import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { STRINGS } from '../../strings'
import { PageHeader } from '../frame/PageHeader'

export type ConversationFrameProps = {
  label: string
  title: string
  detail?: ReactNode
  menu?: ReactNode
  actions?: ReactNode
  intro?: ReactNode
  scrollRef?: RefObject<HTMLDivElement | null>
  onScroll?: () => void
  jump?: { atLatest: boolean; go: () => void }
  footer: ReactNode
  below?: ReactNode
  panel?: ReactNode
  children?: ReactNode
}

const COLUMN = 'mx-auto w-full max-w-3xl px-3 md:px-6'

export function ConversationFrame({
  label,
  title,
  detail,
  menu,
  actions,
  intro,
  scrollRef,
  onScroll,
  jump,
  footer,
  below,
  panel,
  children,
}: ConversationFrameProps) {
  const [scrolled, setScrolled] = useState(false)
  const starting = intro !== undefined
  return (
    <>
      <section aria-label={label} className="flex min-w-0 flex-1 flex-col">
        <PageHeader title={title} detail={detail} menu={menu} lined={scrolled && !starting}>
          {actions}
        </PageHeader>
        <div className={classNames('relative min-h-0', starting ? 'flex-[2] shrink-0' : 'flex-1')}>
          <div
            ref={scrollRef}
            className="transcript-scroll flex h-full flex-col overflow-x-hidden overflow-y-auto overscroll-contain"
            onScroll={(event) => {
              setScrolled(event.currentTarget.scrollTop > 0)
              onScroll?.()
            }}
          >
            {starting ? (
              <div className={classNames(COLUMN, 'mt-auto pt-6 pb-7 text-center')}>{intro}</div>
            ) : (
              <div className={classNames(COLUMN, 'px-4 pt-3 pb-8')}>{children}</div>
            )}
          </div>
          {jump !== undefined && (
            <div className="pointer-events-none absolute inset-x-0 bottom-3 flex justify-center">
              <IconButton
                icon={ArrowDown}
                label={
                  jump.atLatest
                    ? STRINGS.chat.history.jumpToLatest
                    : STRINGS.chat.history.returnToLatest
                }
                variant="secondary"
                round
                onClick={jump.go}
                className="pointer-events-auto shadow-float"
              />
            </div>
          )}
        </div>
        <div
          className={classNames(
            COLUMN,
            'relative shrink-0 pb-[max(0.75rem,env(safe-area-inset-bottom))] md:pb-5',
          )}
        >
          {footer}
        </div>
        {starting && (
          <div className={classNames(COLUMN, 'min-h-0 flex-[3] overflow-y-auto')}>{below}</div>
        )}
      </section>
      {panel}
    </>
  )
}
