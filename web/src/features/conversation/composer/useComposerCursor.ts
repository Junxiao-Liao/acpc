import { useEffect, useRef, useState } from 'react'

const growsByItself = CSS.supports('field-sizing', 'content')

export function useComposerCursor(draft: string, setDraft: (value: string) => void) {
  const areaRef = useRef<HTMLTextAreaElement>(null)
  const cursorRef = useRef(draft.length)
  const pendingCursorRef = useRef<number | null>(null)
  const [cursor, setCursor] = useState(draft.length)

  useEffect(() => {
    const area = areaRef.current
    if (area === null || growsByItself) return
    if (draft === '') {
      area.style.height = ''
      return
    }
    area.style.height = '0px'
    area.style.height = `${Math.min(area.scrollHeight, window.innerHeight * 0.4)}px`
  }, [draft])

  useEffect(() => {
    const area = areaRef.current
    const pending = pendingCursorRef.current
    if (area !== null && pending !== null) {
      const position = Math.min(pending, draft.length)
      area.setSelectionRange(position, position)
      cursorRef.current = position
      setCursor(position)
      pendingCursorRef.current = null
      return
    }
    const position = Math.min(cursorRef.current, draft.length)
    cursorRef.current = position
    setCursor(position)
  }, [draft])

  const setDraftAtCursor = (value: string, position: number) => {
    pendingCursorRef.current = position
    setDraft(value)
  }

  const updateCursor = (area: HTMLTextAreaElement) => {
    cursorRef.current = area.selectionStart
    setCursor(area.selectionStart)
  }

  return { areaRef, cursor, setDraftAtCursor, updateCursor }
}
