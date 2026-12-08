import type { SessionEvent } from './types'

export type Bubble = { id: number; role: 'You' | 'Agent'; text: string }

function chunkText(update: unknown): string | null {
  if (typeof update !== 'object' || update === null) return null
  const candidate = update as { sessionUpdate?: unknown; content?: unknown }
  if (candidate.sessionUpdate !== 'agent_message_chunk') return null
  const content = candidate.content
  if (typeof content !== 'object' || content === null) return null
  const piece = content as { type?: unknown; text?: unknown }
  if (piece.type !== 'text' || typeof piece.text !== 'string') return null
  return piece.text
}

export function projectTranscript(events: SessionEvent[]): Bubble[] {
  const bubbles: Bubble[] = []
  let open = false
  for (const event of events) {
    if (event.kind === 'prompt_submitted') {
      if (typeof event.text === 'string') bubbles.push({ id: event.seq, role: 'You', text: event.text })
      open = false
    } else if (event.kind === 'agent_update') {
      const text = chunkText(event.update)
      if (text !== null) {
        const last = bubbles[bubbles.length - 1]
        if (open && last && last.role === 'Agent') {
          bubbles[bubbles.length - 1] = { ...last, text: last.text + text }
        } else {
          bubbles.push({ id: event.seq, role: 'Agent', text })
        }
        open = true
      }
    } else if (event.kind === 'prompt_finished') {
      open = false
    }
  }
  return bubbles
}
