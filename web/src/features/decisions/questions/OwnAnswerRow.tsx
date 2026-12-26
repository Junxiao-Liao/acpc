import { type KeyboardEvent, type ReactElement, useRef } from 'react'

import { classNames } from '../../../interface/classNames'
import { STRINGS } from '../../../strings'
import { CHOICE_ROW } from './choiceRowStyle'

const LABEL = STRINGS.chat.forms.somethingElse

export type OwnAnswer = { text: string; write: (text: string) => void }

export function OwnAnswerRow({
  own,
  chosen,
  disabled,
  mark,
  onChoose,
  onLeaveUp,
}: {
  own: OwnAnswer
  chosen: boolean
  disabled: boolean
  mark: (focusText: () => void) => ReactElement
  onChoose: () => void
  onLeaveUp: () => void
}) {
  const field = useRef<HTMLTextAreaElement>(null)
  const leaveUp = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key !== 'ArrowUp' || event.currentTarget.selectionEnd > 0) return
    event.preventDefault()
    onLeaveUp()
  }
  return (
    <div
      data-checked={chosen ? '' : undefined}
      data-disabled={disabled ? '' : undefined}
      className={classNames(CHOICE_ROW, 'has-[textarea:focus-visible]:border-accent')}
    >
      {mark(() => field.current?.focus())}
      <textarea
        ref={field}
        rows={1}
        value={own.text}
        disabled={disabled}
        autoComplete="off"
        aria-label={LABEL}
        placeholder={LABEL}
        onClick={onChoose}
        onChange={(event) => own.write(event.currentTarget.value)}
        onKeyDown={leaveUp}
        className="field-sizing-content -my-2.5 max-h-40 min-w-0 flex-1 resize-none bg-transparent py-2.5 outline-none placeholder:text-text-secondary touch:text-[1rem]"
      />
    </div>
  )
}
