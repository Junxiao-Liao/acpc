import { useEffect, useRef, useState } from 'react'
import type { FormEvent, KeyboardEvent, ReactNode } from 'react'

import { STRINGS } from '../../strings'

type ComposerProps = {
  draft: string
  setDraft: (value: string) => void
  onSend: () => Promise<boolean>
  disabled: boolean
  sending: boolean
  placeholder?: string
  label?: string
  control?: ReactNode
}

function coarsePointer(): boolean {
  return typeof window.matchMedia === 'function' && window.matchMedia('(pointer: coarse)').matches
}

export function Composer({
  draft,
  setDraft,
  onSend,
  disabled,
  sending,
  placeholder = STRINGS.chat.composer.writeMessage,
  label = STRINGS.chat.composer.message,
  control,
}: ComposerProps) {
  const areaRef = useRef<HTMLTextAreaElement>(null)
  const [composing, setComposing] = useState(false)

  useEffect(() => {
    const area = areaRef.current
    if (area === null) return
    area.style.height = '0px'
    area.style.height = `${Math.min(area.scrollHeight, 180)}px`
  }, [draft])

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (disabled || sending || draft.trim() === '') return
    void onSend()
  }

  const keyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key !== 'Enter' || event.shiftKey || composing || event.nativeEvent.isComposing || coarsePointer()) return
    event.preventDefault()
    event.currentTarget.form?.requestSubmit()
  }

  return (
    <form className="composer" onSubmit={submit}>
      <label className="composer-label" htmlFor="composer-message">{label}</label>
      {control !== undefined && <div className="composer-control">{control}</div>}
      <div className="composer-row">
        <textarea
          ref={areaRef}
          id="composer-message"
          rows={2}
          maxLength={3000}
          value={draft}
          placeholder={placeholder}
          onChange={(event) => setDraft(event.target.value)}
          onKeyDown={keyDown}
          onCompositionStart={() => setComposing(true)}
          onCompositionEnd={() => setComposing(false)}
          disabled={disabled}
        />
        <button className="send-button" type="submit" disabled={disabled || sending || draft.trim() === ''}>
          {STRINGS.chat.composer.send}
        </button>
      </div>
    </form>
  )
}
