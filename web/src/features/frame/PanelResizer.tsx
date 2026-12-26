import { type KeyboardEvent, type PointerEvent, useRef } from 'react'

import { STRINGS } from '../../strings'

export const PANEL_WIDTH = { least: 400, usual: 460 }

const CONVERSATION_LEAST = 400

const STEP = 24

export const mostPanelWidth = (room: number) =>
  Math.floor(Math.max(room / 2, room - CONVERSATION_LEAST))

export const panelWidthWithin = (width: number, most: number) =>
  Math.min(most, Math.max(PANEL_WIDTH.least, Math.round(width)))

export function PanelResizer({
  width,
  most,
  onChange,
  onEnd,
}: {
  width: number
  most: number
  onChange: (width: number) => void
  onEnd: (width: number) => void
}) {
  const start = useRef<{ x: number; width: number } | null>(null)
  const widthAt = (event: PointerEvent) =>
    panelWidthWithin(
      (start.current?.width ?? width) + (start.current?.x ?? 0) - event.clientX,
      most,
    )
  const keyDown = (event: KeyboardEvent) => {
    const direction = event.key === 'ArrowLeft' ? 1 : event.key === 'ArrowRight' ? -1 : 0
    if (direction === 0) return
    event.preventDefault()
    const next = panelWidthWithin(width + direction * STEP, most)
    onChange(next)
    onEnd(next)
  }
  return (
    <hr
      aria-label={STRINGS.frame.resizePanel}
      aria-orientation="vertical"
      aria-valuemin={PANEL_WIDTH.least}
      aria-valuemax={most}
      aria-valuenow={width}
      tabIndex={0}
      className="absolute inset-y-0 -left-1 z-1 h-full w-2 border-0 cursor-col-resize touch-none after:absolute after:inset-y-0 after:left-1 after:w-px after:bg-border after:transition-colors hover:after:bg-accent focus-visible:outline-none focus-visible:after:w-0.5 focus-visible:after:bg-accent"
      onKeyDown={keyDown}
      onPointerDown={(event) => {
        event.currentTarget.setPointerCapture(event.pointerId)
        start.current = { x: event.clientX, width }
      }}
      onPointerMove={(event) => {
        if (start.current !== null) onChange(widthAt(event))
      }}
      onPointerUp={(event) => {
        if (start.current === null) return
        const next = widthAt(event)
        start.current = null
        onEnd(next)
      }}
    />
  )
}
