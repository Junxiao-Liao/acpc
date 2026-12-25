import { memo, useEffect, useRef, useState } from 'react'

import type { CodePart } from './highlightedParts'

const MAX_HIGHLIGHTED = 48 * 1024
const GROWING_PAUSE_MS = 120

type Highlighted = { text: string; language: string; parts: readonly CodePart[] }

function useHighlighted(language: string, text: string): Highlighted | null {
  const [highlighted, setHighlighted] = useState<Highlighted | null>(null)
  const wanted = useRef(text)
  const timer = useRef<number | null>(null)
  const colored = highlighted?.text === text && highlighted.language === language
  wanted.current = text

  useEffect(() => {
    if (language === '' || colored || text.length > MAX_HIGHLIGHTED || timer.current !== null)
      return
    timer.current = window.setTimeout(
      () => {
        timer.current = null
        void import('./codeLanguages').then(({ highlightCode }) => {
          const current = wanted.current
          const parts = highlightCode(language, current)
          if (parts !== null) setHighlighted({ text: current, language, parts })
        })
      },
      highlighted === null ? 0 : GROWING_PAUSE_MS,
    )
  }, [colored, highlighted, language, text])

  useEffect(
    () => () => {
      if (timer.current !== null) window.clearTimeout(timer.current)
      timer.current = null
    },
    [],
  )
  return highlighted
}

export const HighlightedCode = memo(function HighlightedCode({
  language,
  text,
}: {
  language: string
  text: string
}) {
  const highlighted = useHighlighted(language, text)
  const usable = highlighted?.language === language && text.startsWith(highlighted.text)
  if (!usable) return <code>{text}</code>
  let position = 0
  return (
    <code>
      {highlighted.parts.map((part) => {
        const key = position
        position += part.text.length
        return part.className === undefined ? (
          part.text
        ) : (
          <span key={key} className={part.className}>
            {part.text}
          </span>
        )
      })}
      {text.slice(highlighted.text.length)}
    </code>
  )
})
