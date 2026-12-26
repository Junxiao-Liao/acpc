import { memo, useEffect, useRef, useState } from 'react'

import type { CodePart } from './highlightedParts'

const LONGEST_COLORED = 256 * 1024
const LONGEST_COLORED_WHILE_GROWING = 48 * 1024
const GROWING_PAUSE_MS = 120

type Highlighted = { text: string; language: string; parts: readonly CodePart[] }

function useHighlighted(language: string, text: string, growing: boolean): Highlighted | null {
  const [highlighted, setHighlighted] = useState<Highlighted | null>(null)
  const wanted = useRef(text)
  const timer = useRef<number | null>(null)
  const colored = highlighted?.text === text && highlighted.language === language
  const tooLong = text.length > (growing ? LONGEST_COLORED_WHILE_GROWING : LONGEST_COLORED)
  wanted.current = text

  useEffect(() => {
    if (language === '' || text === '' || colored || tooLong || timer.current !== null) return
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
  }, [colored, highlighted, language, text, tooLong])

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
  growing = false,
}: {
  language: string
  text: string
  growing?: boolean
}) {
  const highlighted = useHighlighted(language, text, growing)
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
