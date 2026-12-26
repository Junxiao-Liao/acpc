import { type RefObject, useEffect, useState } from 'react'

export type SelectedExcerpt = { text: string; left: number; top: number; bottom: number }

const SETTLED_AFTER_MS = 200

const plain = (text: string): string =>
  text
    .replace(/\u00a0/g, ' ')
    .replace(/\n{3,}/g, '\n\n')
    .replace(/^\s*\n/, '')
    .trimEnd()

const sourceOf = (node: Node): string | undefined => {
  const element = node instanceof Element ? node : node.parentElement
  return element?.closest<HTMLElement>('[data-quote-from]')?.dataset.quoteFrom
}

function endInside(area: HTMLElement, selection: Selection) {
  const { anchorNode, anchorOffset, focusNode } = selection
  if (anchorNode === null || focusNode === null) return
  if (!area.contains(anchorNode) || area.contains(focusNode)) return
  const goesUp = anchorNode.compareDocumentPosition(focusNode) & Node.DOCUMENT_POSITION_PRECEDING
  const text = area.firstElementChild ?? area
  selection.setBaseAndExtent(anchorNode, anchorOffset, text, goesUp ? 0 : text.childNodes.length)
}

function excerptWithin(area: HTMLElement): SelectedExcerpt | null {
  const selection = document.getSelection()
  if (selection === null || selection.isCollapsed || selection.rangeCount === 0) return null
  endInside(area, selection)
  const range = selection.getRangeAt(0)
  if (!area.contains(range.commonAncestorContainer)) return null
  const text = plain(selection.toString())
  if (text === '') return null
  const source = sourceOf(range.commonAncestorContainer)
  const place = area.getBoundingClientRect()
  const selected = range.getBoundingClientRect()
  return {
    text: source === undefined ? text : `${source}:\n${text}`,
    left: selected.left + selected.width / 2 - place.left,
    top: selected.top - place.top + area.scrollTop,
    bottom: selected.bottom - place.top + area.scrollTop,
  }
}

export function useSelectedExcerpt(
  area: RefObject<HTMLElement | null>,
  open: boolean,
): [SelectedExcerpt | null, () => void] {
  const [excerpt, setExcerpt] = useState<SelectedExcerpt | null>(null)
  useEffect(() => {
    if (!open) {
      setExcerpt(null)
      return
    }
    const watching = new AbortController()
    const options = { signal: watching.signal }
    let timer = 0
    let dragging = false
    const read = () => {
      window.clearTimeout(timer)
      setExcerpt(area.current === null || dragging ? null : excerptWithin(area.current))
    }
    document.addEventListener(
      'selectionchange',
      () => {
        window.clearTimeout(timer)
        if (document.getSelection()?.isCollapsed !== false) setExcerpt(null)
        else timer = window.setTimeout(read, SETTLED_AFTER_MS)
      },
      options,
    )
    document.addEventListener(
      'pointerdown',
      ({ pointerType }) => {
        dragging = pointerType === 'mouse'
      },
      options,
    )
    for (const ended of ['pointerup', 'pointercancel'])
      document.addEventListener(
        ended,
        () => {
          if (!dragging) return
          dragging = false
          timer = window.setTimeout(read)
        },
        options,
      )
    const resized = new ResizeObserver(() =>
      setExcerpt((shown) =>
        shown === null || area.current === null ? null : excerptWithin(area.current),
      ),
    )
    if (area.current?.firstElementChild) resized.observe(area.current.firstElementChild)
    return () => {
      window.clearTimeout(timer)
      watching.abort()
      resized.disconnect()
    }
  }, [area, open])
  return [excerpt, () => setExcerpt(null)]
}
