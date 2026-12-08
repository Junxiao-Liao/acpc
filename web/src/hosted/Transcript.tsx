import type { SessionEvent } from './types'
import { projectTranscript } from './transcript'

export function Transcript({ events }: { events: SessionEvent[] }) {
  const bubbles = projectTranscript(events)
  if (bubbles.length === 0) {
    return <div className="transcript-empty">No notes yet. Start the conversation below.</div>
  }
  return (
    <ol className="transcript" aria-label="Transcript">
      {bubbles.map((bubble) => (
        <li key={bubble.id} className={bubble.role === 'You' ? 'bubble bubble-you' : 'bubble bubble-agent'}>
          <span className="bubble-role">{bubble.role}</span>
          <p className="bubble-text">{bubble.text}</p>
        </li>
      ))}
    </ol>
  )
}
