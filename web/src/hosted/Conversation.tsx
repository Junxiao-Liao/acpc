import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { ArtifactPane } from './ArtifactPane'
import { PermissionPrompt } from './PermissionPrompt'
import { pendingPermissions } from './permissions'
import { SecretFormPrompt } from './SecretFormPrompt'
import { SecretTurnControls } from './SecretTurnControls'
import { pendingForms } from './formProjection'
import { projectSecretTurns } from './turnProjection'
import type { Artifact } from './artifacts'
import { useConversation } from './useConversation'
import { Transcript } from './Transcript'
import type { Conversation as Selection } from './types'

export function Conversation({ selection, onClosed }: { selection: Selection; onClosed: (id: string) => void }) {
  const view = useConversation(selection, onClosed)
  const [draft, setDraft] = useState('')
  const [preview, setPreview] = useState<Artifact | null>(null)
  const scrollRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const sentRef = useRef(false)

  useEffect(() => {
    const region = scrollRef.current
    if (region === null) return
    if (stickRef.current || sentRef.current) region.scrollTop = region.scrollHeight
    sentRef.current = false
  }, [view.events])

  useEffect(() => {
    setDraft('')
    setPreview(null)
    stickRef.current = true
  }, [selection.id, selection.kind])

  useEffect(() => {
    if (view.closed) setPreview(null)
  }, [view.closed])

  const onScroll = () => {
    const region = scrollRef.current
    if (region === null) return
    stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
  }

  const approvals = selection.kind === 'secret' && !view.closed ? pendingPermissions(view.events) : []
  const forms = selection.kind === 'secret' && !view.closed ? pendingForms(view.events) : []

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    const text = draft.trim()
    if (text === '' || view.sending || !view.ready || view.closed) return
    sentRef.current = true
    const accepted = await view.send(text)
    if (accepted) setDraft('')
    else sentRef.current = false
  }

  return (
    <section className="conversation" aria-label="Conversation">
      <header className="conversation-header">
        <h2>{selection.title}</h2>
        {selection.kind === 'secret' && (
          <div className="secret-tools">
            <span className="memory-chip">Memory only</span>
            <button type="button" className="quiet-button" onClick={() => void view.closeChat()} disabled={view.closing}>
              Close Secret Chat
            </button>
          </div>
        )}
      </header>
      <div className="conversation-content">
        <div className="transcript-scroll" ref={scrollRef} onScroll={onScroll}>
          <Transcript events={view.events} onPreview={setPreview} />
        </div>
        {!view.closed && preview !== null && (
          <ArtifactPane artifact={preview} onClose={() => setPreview(null)} />
        )}
      </div>
      {forms.length > 0 && (
        <section className="permission-prompts" aria-label="Pending forms">
          {forms.map((form) => (
            <SecretFormPrompt chatId={selection.id} pending={form} key={form.id} />
          ))}
        </section>
      )}
      {approvals.length > 0 && (
        <section className="permission-prompts" aria-label="Pending approvals">
          {approvals.map((card) => (
            <PermissionPrompt key={card.id} card={card} decide={view.decidePermission} />
          ))}
        </section>
      )}
      {selection.kind === 'secret' && !view.closed && (
        <SecretTurnControls turns={projectSecretTurns(view.events)} stop={view.stopTurn} />
      )}
      {view.notice !== null && <p role="status" className="conversation-notice">{view.notice}</p>}
      <form className="composer" onSubmit={submit}>
        <label htmlFor="composer-message">Message</label>
        <div className="composer-row">
          <textarea
            id="composer-message"
            rows={3}
            maxLength={3000}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            disabled={view.closed || view.sending}
          />
          <button type="submit" disabled={!view.ready || view.sending || view.closed || draft.trim() === ''}>
            Send
          </button>
        </div>
      </form>
    </section>
  )
}
