import { X } from 'lucide-react'

import { IconButton } from '../../interface/actions/IconButton'
import { STRINGS } from '../../strings'
import { Excerpt } from './Excerpt'
import type { QuotedReplies } from './useQuotedReplies'

const TEXT = STRINGS.chat.quotes

export function ReplyCards({ replies, setNote, remove }: QuotedReplies) {
  if (replies.length === 0) return null
  return (
    <ul
      aria-label={TEXT.excerpts}
      className="flex max-h-[30dvh] flex-col gap-1.5 overflow-y-auto px-2 pt-2"
    >
      {replies.map(({ excerpt, note }, index) => (
        <li
          key={`reply-${String(index)}`}
          className="flex items-start gap-1 rounded-control bg-surface-hover py-1 pr-1 pl-3"
        >
          <div className="min-w-0 flex-1 py-1.25 touch:py-3">
            <Excerpt text={excerpt} />
            {index < replies.length - 1 && (
              <textarea
                rows={1}
                aria-label={TEXT.note}
                placeholder={TEXT.reply}
                value={note}
                onChange={(event) => setNote(index, event.target.value)}
                className="field-sizing-content mt-1.5 block w-full resize-none bg-transparent text-interface outline-none touch:text-[1rem]"
              />
            )}
          </div>
          <IconButton icon={X} size="small" label={TEXT.remove} onClick={() => remove(index)} />
        </li>
      ))}
    </ul>
  )
}
