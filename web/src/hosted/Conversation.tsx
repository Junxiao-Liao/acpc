import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { ArtifactPane } from './ArtifactPane'
import type { Artifact } from './artifacts'
import { pendingForms } from './formProjection'
import { ModelSearchControl } from './ModelSearchControl'
import { PermissionPrompt } from './PermissionPrompt'
import { pendingPermissions } from './permissions'
import { ResearchPanel } from './ResearchPanel'
import { SecretFormPrompt } from './SecretFormPrompt'
import { SecretTurnControls } from './SecretTurnControls'
import { Transcript } from './Transcript'
import { projectSecretTurns } from './turnProjection'
import type { Conversation as Selection } from './types'
import { UsageBadge } from './UsageBadge'
import { useConversation } from './useConversation'

export function Conversation({ selection, onClosed }: { selection: Selection; onClosed: (id: string) => void }) {
  const view = useConversation(selection, onClosed)
  const [draft, setDraft] = useState('')
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [showResearch, setShowResearch] = useState(false)
  const [showSwitch, setShowSwitch] = useState(false)
  const [targetHarness, setTargetHarness] = useState('')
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
    setShowResearch(false)
    setShowSwitch(false)
    setTargetHarness('')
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

  const interactive = (selection.kind === 'secret' || selection.kind === 'work') && !view.closed
  const approvals = interactive ? pendingPermissions(view.events) : []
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

  const submitSwitch = async (event: FormEvent) => {
    event.preventDefault()
    const next = targetHarness.trim()
    if (next === '') return
    const ok = await view.switchHarness(next)
    if (ok) {
      setTargetHarness('')
      setShowSwitch(false)
    }
  }

  return (
    <section className="conversation" aria-label="Conversation">
      <header className="conversation-header">
        <div className="conversation-title-group">
          <h2>{selection.title}</h2>
          {selection.kind === 'work' && (
            <span className="work-chip">
              {selection.origin === 'local' ? 'Remote local work' : 'Hosted work'}
              {selection.harness ? ` · ${selection.harness}` : ''}
            </span>
          )}
          <UsageBadge events={view.events} />
        </div>
        <div className="secret-tools">
          {(selection.kind === 'cloud' || selection.kind === 'work') && !view.closed && (
            <>
              <button type="button" className="quiet-button" onClick={() => setShowResearch((v) => !v)}>
                Research
              </button>
              <button type="button" className="quiet-button" onClick={() => setShowSwitch((v) => !v)}>
                Switch harness
              </button>
            </>
          )}
          {selection.kind === 'work' && !view.closed && (
            <ModelSearchControl
              search={view.searchModels}
              onSelect={async (modelId) => {
                await view.selectModel(modelId)
              }}
            />
          )}
          {selection.kind === 'secret' && (
            <>
              <span className="memory-chip">Memory only</span>
              <button type="button" className="quiet-button" onClick={() => void view.closeChat()} disabled={view.closing}>
                Close Secret Chat
              </button>
            </>
          )}
          {selection.kind === 'work' && (
            <button type="button" className="quiet-button" onClick={() => void view.closeChat()} disabled={view.closing}>
              Detach work
            </button>
          )}
        </div>
      </header>
      {showSwitch && !view.closed && (
        <section className="create-panel" aria-label="Switch harness">
          <form className="create-form" onSubmit={(event) => void submitSwitch(event)}>
            <label htmlFor="switch-harness-name">Target harness</label>
            <input
              id="switch-harness-name"
              type="text"
              maxLength={120}
              value={targetHarness}
              placeholder="e.g. lh or codex"
              onChange={(event) => setTargetHarness(event.currentTarget.value)}
              required
            />
            <button type="submit">Switch harness</button>
          </form>
        </section>
      )}
      {showResearch && !view.closed && (
        <ResearchPanel
          evidence={view.researchEvidence}
          busy={view.sending}
          onRun={async (topic, depth) => {
            await view.runResearch(topic, depth)
          }}
          onClose={() => setShowResearch(false)}
        />
      )}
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
      {interactive && (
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
            placeholder="Message... (Enter to send, Shift+Enter for newline)"
            onChange={(event) => setDraft(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                event.preventDefault()
                event.currentTarget.form?.requestSubmit()
              }
            }}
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
