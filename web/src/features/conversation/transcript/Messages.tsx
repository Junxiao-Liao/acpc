import type { ReactNode } from 'react'
import { Fragment, memo, useMemo, useState } from 'react'

import { CopyButton } from '../../../interface/actions/CopyButton'
import { classNames } from '../../../interface/classNames'
import { STRINGS } from '../../../strings'
import { Excerpt } from '../../quotes/Excerpt'
import { readReplies } from '../../quotes/quotedReplies'
import { Markdown } from '../markdown/Markdown'

const timeOf = (at: number): string =>
  new Date(at).toLocaleTimeString(STRINGS.common.locale, { hour: '2-digit', minute: '2-digit' })

const REVEALED_BY = {
  message:
    '-mr-1.5 -mb-2 opacity-0 group-focus-within/message:opacity-100 group-hover/message:opacity-100 touch:hidden',
  turn: '-ml-1.5 opacity-0 group-focus-within/turn:opacity-100 group-hover/turn:opacity-100 touch:-ml-3.5 touch:opacity-100',
  always: '-ml-1.5 touch:-ml-3.5',
}

export function MessageActions({
  text,
  at,
  revealedBy,
  children,
}: {
  text: string
  at?: number
  revealedBy: keyof typeof REVEALED_BY
  children?: ReactNode
}) {
  return (
    <div
      className={classNames(
        'flex h-8 items-center gap-1 text-note text-text-tertiary transition-opacity touch:h-11',
        REVEALED_BY[revealedBy],
      )}
    >
      <CopyButton text={text} />
      {children}
      {at !== undefined && (
        <time
          dateTime={new Date(at).toISOString()}
          className="px-1 opacity-0 transition-opacity group-hover/message:opacity-100 group-hover/turn:opacity-100"
        >
          {timeOf(at)}
        </time>
      )}
    </div>
  )
}

const MESSAGE_TEXT = 'text-conversation wrap-anywhere whitespace-pre-wrap'

const LONG_MESSAGE_CHARS = 1400
const LONG_MESSAGE_LINES = 16

const isLong = (text: string): boolean =>
  text.length > LONG_MESSAGE_CHARS || text.split('\n').length > LONG_MESSAGE_LINES

export const UserMessage = memo(function UserMessage({
  text,
  at,
  label = STRINGS.chat.transcript.you,
}: {
  text: string
  at?: number
  label?: string
}) {
  const [whole, setWhole] = useState(false)
  const { replies, text: said } = useMemo(() => readReplies(text), [text])
  const long = isLong(said)
  return (
    <div className="group/message flex flex-col items-end">
      <div className="max-w-[85%] rounded-bubble bg-surface-hover px-4 py-2.5 md:max-w-[80%]">
        <span className="sr-only">
          {label}
          {STRINGS.common.separators.colon}
        </span>
        <div className="flex flex-col gap-2">
          {replies.map(({ excerpt, note }, index) => (
            <Fragment key={`reply-${String(index)}`}>
              <Excerpt text={excerpt} />
              {note !== '' && <p className={classNames(MESSAGE_TEXT, 'mb-1')}>{note}</p>}
            </Fragment>
          ))}
          <p className={classNames(MESSAGE_TEXT, long && !whole && 'line-clamp-10')}>{said}</p>
        </div>
        {long && (
          <button
            type="button"
            aria-expanded={whole}
            onClick={() => setWhole(!whole)}
            className="mt-1 text-meta font-medium text-text-secondary hover:text-text touch:min-h-11"
          >
            {whole ? STRINGS.chat.transcript.showLess : STRINGS.chat.transcript.showAll}
          </button>
        )}
      </div>
      <MessageActions text={text} at={at} revealedBy="message" />
    </div>
  )
})

export const AgentMessage = memo(function AgentMessage({
  text,
  growing,
}: {
  text: string
  growing: boolean
}) {
  return <Markdown source={text} growing={growing} />
})
