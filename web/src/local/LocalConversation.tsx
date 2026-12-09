import { useState } from 'react'
import type { FormEvent } from 'react'

import type { Artifact } from '../hosted/artifacts'
import { ArtifactPane } from '../hosted/ArtifactPane'
import { Transcript } from '../hosted/Transcript'
import { useLocalEvents } from './useLocalEvents'

type Props = {
  id: string
  active: boolean
  busy: boolean
  onResume: () => void
  onRelease: () => void
}

export function LocalConversation({ id, active, busy, onResume, onRelease }: Props) {
  const { events, failed } = useLocalEvents(id)
  const [draft, setDraft] = useState('')
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [notice, setNotice] = useState('')
  const [sending, setSending] = useState(false)

  const send = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const api = window.acpcLocal
    if (api === undefined || !active || sending || busy) return
    if (draft.trim() === '' || draft.length > 3000) return
    setSending(true)
    try {
      const reply = await api.prompt(id, draft)
      if (reply.status === 202) {
        setDraft('')
        setNotice('')
      } else {
        setNotice('Could not send the message. Try again.')
      }
    } catch {
      setNotice('Could not send the message. Try again.')
    } finally {
      setSending(false)
    }
  }

  return (
    <section className="conversation" aria-label="Conversation">
      <header className="conversation-header">
        <h2>{id.slice(0, 8)}</h2>
        {active ? (
          <button type="button" className="quiet-button" disabled={busy} onClick={onRelease}>
            Stop session
          </button>
        ) : (
          <button type="button" className="quiet-button" disabled={busy} onClick={onResume}>
            Resume session
          </button>
        )}
      </header>
      <div className="conversation-content">
        <div className="transcript-scroll">
          <Transcript events={events} onPreview={setPreview} />
        </div>
        {preview !== null && <ArtifactPane artifact={preview} onClose={() => setPreview(null)} />}
      </div>
      {failed && (
        <p role="status" className="conversation-notice">
          Lost contact with the local host. Retrying.
        </p>
      )}
      {notice !== '' && (
        <p role="status" className="conversation-notice">
          {notice}
        </p>
      )}
      <form className="composer" onSubmit={(event) => void send(event)}>
        <label htmlFor="composer-message">Message</label>
        <div className="composer-row">
          <textarea
            id="composer-message"
            rows={3}
            maxLength={3000}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            disabled={!active || sending || busy}
          />
          <button type="submit" disabled={!active || sending || busy || draft.trim() === ''}>
            Send
          </button>
        </div>
      </form>
    </section>
  )
}
