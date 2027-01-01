import { type ReactNode, useState } from 'react'

import { classNames } from '../../interface/classNames'
import { PageHeader } from '../frame/PageHeader'
import { ReplyToSelection } from '../quotes/ReplyToSelection'
import { JumpButton } from './JumpButton'
import type { ConversationScroll } from './useConversationScroll'

export type ConversationFrameProps = {
  label: string
  title: string
  detail?: ReactNode
  place?: ReactNode
  menu?: ReactNode
  actions?: ReactNode
  status?: ReactNode
  intro?: ReactNode
  scroll?: ConversationScroll
  jump?: { label: string; go: () => void }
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
  place,
  menu,
  actions,
  status,
  intro,
  scroll,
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
      <section aria-label={label} className="window-column flex min-w-0 flex-1 flex-col">
        <PageHeader
          title={title}
          detail={detail}
          place={place}
          menu={menu}
          lined={scrolled && !starting}
          titleShown={!starting || menu !== undefined}
        >
          {status}
          {actions}
        </PageHeader>
        <div className={classNames('relative min-h-0', starting ? 'flex-[2] shrink-0' : 'flex-1')}>
          <div
            ref={scroll?.areaRef}
            className="transcript-scroll relative flex h-full flex-col overflow-x-hidden overflow-y-auto overscroll-contain"
            onScroll={(event) => {
              setScrolled(event.currentTarget.scrollTop > 0)
              scroll?.onScroll()
            }}
            onClickCapture={scroll?.onClick}
          >
            <div
              ref={scroll?.contentRef}
              className={classNames(
                COLUMN,
                starting ? 'mt-auto pt-6 pb-7 text-center' : 'px-4 pt-4 pb-6',
              )}
            >
              {starting ? intro : children}
            </div>
            {scroll !== undefined && <ReplyToSelection area={scroll.areaRef} />}
          </div>
          {jump !== undefined && <JumpButton {...jump} />}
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
