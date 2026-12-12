import { useCallback, useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import type { Artifact } from '../hosted/artifacts'
import { ArtifactPane } from '../hosted/ArtifactPane'
import type { FormDecision } from '../hosted/formProjection'
import { pendingForms } from '../hosted/formProjection'
import { ModelSearchControl } from '../hosted/ModelSearchControl'
import { PermissionPrompt } from '../hosted/PermissionPrompt'
import type { PermissionDecision } from '../hosted/permissions'
import { pendingPermissions } from '../hosted/permissions'
import { SecretTurnControls } from '../hosted/SecretTurnControls'
import { Transcript } from '../hosted/Transcript'
import { projectSecretTurns } from '../hosted/turnProjection'
import type { ModelSearchResult } from '../hosted/types'
import { UsageBadge } from '../hosted/UsageBadge'
import type { Harness } from './api'
import { replyError } from './api'
import { useLocalEvents } from './useLocalEvents'

type Props = {
  id: string
  active: boolean
  busy: boolean
  harnesses: Harness[]
  onResume: () => void
  onRelease: () => void
}

export function LocalConversation({ id, active, busy, harnesses, onResume, onRelease }: Props) {
  const { events, failed } = useLocalEvents(id)
  const [draft, setDraft] = useState('')
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [notice, setNotice] = useState('')
  const [sending, setSending] = useState(false)
  const [actionBusy, setActionBusy] = useState(false)
  const [currentModel, setCurrentModel] = useState<string | undefined>(undefined)
  const [switchTarget, setSwitchTarget] = useState('')
  const [showBridge, setShowBridge] = useState(false)
  const [bridgeHost, setBridgeHost] = useState('')
  const [bridgeToken, setBridgeToken] = useState('')
  const [bridged, setBridged] = useState(false)
  const [formInputs, setFormInputs] = useState<Record<string, string>>({})
  const notifiedIds = useRef<Set<string>>(new Set())

  const approvals = active ? pendingPermissions(events) : []
  const forms = active ? pendingForms(events) : []
  const turns = projectSecretTurns(events)
  const workers = projectWorkers(events)

  const refreshControls = useCallback(async () => {
    const api = window.acpcLocal
    if (api === undefined || !active) {
      setCurrentModel(undefined)
      return
    }
    try {
      const reply = await api.controls(id)
      if (reply.status === 200 && reply.data !== null) {
        setCurrentModel(reply.data.current_model)
      }
    } catch {
      // keep previous model readout
    }
  }, [active, id])

  useEffect(() => {
    void refreshControls()
  }, [refreshControls])

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) return
    for (const card of approvals) {
      if (!notifiedIds.current.has(card.id)) {
        notifiedIds.current.add(card.id)
        if (!document.hasFocus()) void api.notify('Approval needed in acpc', card.title)
      }
    }
    for (const form of forms) {
      if (!notifiedIds.current.has(form.id)) {
        notifiedIds.current.add(form.id)
        if (!document.hasFocus()) void api.notify('Form input needed in acpc', form.message)
      }
    }
  }, [active, approvals, forms])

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
        setNotice(replyError(reply, 'Could not send the message. Try again.'))
      }
    } catch {
      setNotice('Could not send the message. Try again.')
    } finally {
      setSending(false)
    }
  }

  const decidePermission = useCallback(
    async (decisionId: string, decision: PermissionDecision): Promise<boolean> => {
      const api = window.acpcLocal
      if (api === undefined || !active) return false
      try {
        const reply = await api.resolvePermission(id, decisionId, decision)
        if (reply.status >= 200 && reply.status < 300) return true
        setNotice(replyError(reply, 'Could not record the approval decision.'))
        return false
      } catch {
        setNotice('Could not record the approval decision.')
        return false
      }
    },
    [active, id],
  )

  const submitForm = async (decisionId: string, action: 'accept' | 'decline' | 'cancel') => {
    const api = window.acpcLocal
    if (api === undefined || !active || actionBusy) return
    setActionBusy(true)
    try {
      if (action === 'accept') {
        const raw = formInputs[decisionId] ?? '{}'
        const parsed = JSON.parse(raw) as Record<string, unknown>
        if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
          setNotice('Form answer must be a JSON object.')
          return
        }
        const reply = await api.resolveForm(id, decisionId, {
          action: 'accept',
          content: parsed as Extract<FormDecision, { action: 'accept' }>['content'],
        })
        if (reply.status < 200 || reply.status >= 300) {
          setNotice(replyError(reply, 'Could not submit the form answer.'))
          return
        }
      } else {
        const reply = await api.resolveForm(id, decisionId, { action })
        if (reply.status < 200 || reply.status >= 300) {
          setNotice(replyError(reply, 'Could not submit the form answer.'))
          return
        }
      }
      setNotice('')
    } catch {
      setNotice('Could not submit the form answer.')
    } finally {
      setActionBusy(false)
    }
  }

  const stopTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const api = window.acpcLocal
      if (api === undefined || !active) return false
      try {
        const reply = await api.cancelTurn(id, turnId)
        return reply.status >= 200 && reply.status < 300 && reply.data?.requested === true
      } catch {
        return false
      }
    },
    [active, id],
  )

  const switchHarness = async () => {
    const api = window.acpcLocal
    if (api === undefined || !active || switchTarget === '' || actionBusy) return
    setActionBusy(true)
    setNotice(`Switching harness to ${switchTarget}...`)
    try {
      const reply = await api.switchHarness(id, switchTarget)
      if (reply.status >= 200 && reply.status < 300) {
        setNotice(`Switched harness to ${switchTarget}.`)
        setSwitchTarget('')
        await refreshControls()
      } else {
        setNotice(
          replyError(reply, 'Could not switch harness while turns are running or target is invalid.'),
        )
      }
    } catch {
      setNotice('Could not switch harness.')
    } finally {
      setActionBusy(false)
    }
  }

  const searchModels = useCallback(
    async (query: string): Promise<ModelSearchResult> => {
      const api = window.acpcLocal
      if (api === undefined || !active) {
        return { guidance: 'Resume the session to search models.', matches: [], total_available: 0 }
      }
      const reply = await api.searchModels(id, query)
      if (reply.status === 200 && reply.data !== null) return reply.data
      return {
        guidance: replyError(reply, 'Model catalog unavailable.'),
        matches: [],
        total_available: 0,
      }
    },
    [active, id],
  )

  const selectModel = useCallback(
    async (modelId: string) => {
      const api = window.acpcLocal
      if (api === undefined || !active || actionBusy) return
      setActionBusy(true)
      try {
        const reply = await api.setModel(id, modelId)
        if (reply.status === 200) {
          setCurrentModel(modelId)
          setNotice(`Model changed to ${modelId}.`)
        } else {
          setNotice(replyError(reply, 'Could not change model.'))
        }
      } finally {
        setActionBusy(false)
      }
    },
    [active, actionBusy, id],
  )

  const connectBridge = async (event: FormEvent) => {
    event.preventDefault()
    const api = window.acpcLocal
    if (api === undefined || !active || actionBusy) return
    setActionBusy(true)
    try {
      const result = await api.bridgeConnect(
        id,
        switchTarget || harnesses[0]?.id || 'local',
        bridgeHost,
        bridgeToken,
      )
      if (result.ok) {
        setBridged(true)
        setShowBridge(false)
        setBridgeToken('')
        setNotice('Live remote-control bridge connected.')
      } else {
        setNotice(result.error ?? 'Could not connect remote bridge.')
      }
    } finally {
      setActionBusy(false)
    }
  }

  const disconnectBridge = async () => {
    const api = window.acpcLocal
    if (api === undefined || actionBusy) return
    setActionBusy(true)
    try {
      await api.bridgeDisconnect(id)
      setBridged(false)
      setNotice('Remote-control bridge disconnected.')
    } finally {
      setActionBusy(false)
    }
  }

  return (
    <section className="conversation" aria-label="Conversation">
      <header className="conversation-header">
        <div className="conversation-title-group">
          <h2>{id.slice(0, 8)}</h2>
          {bridged && <span className="work-chip">Bridge live</span>}
          <UsageBadge events={events} />
        </div>
        <div className="secret-tools">
          {active && harnesses.length > 1 && (
            <>
              <select
                aria-label="Switch harness"
                value={switchTarget}
                disabled={actionBusy || busy}
                onChange={(event) => setSwitchTarget(event.currentTarget.value)}
              >
                <option value="">Switch harness...</option>
                {harnesses.map((item) => (
                  <option key={item.id} value={item.id}>
                    {item.id}
                  </option>
                ))}
              </select>
              <button
                type="button"
                className="quiet-button"
                disabled={actionBusy || busy || switchTarget === ''}
                onClick={() => void switchHarness()}
              >
                Switch
              </button>
            </>
          )}
          {active && (
            <ModelSearchControl
              currentModel={currentModel}
              disabled={actionBusy || busy}
              search={searchModels}
              onSelect={selectModel}
            />
          )}
          {active &&
            (bridged ? (
              <button
                type="button"
                className="quiet-button"
                disabled={actionBusy || busy}
                onClick={() => void disconnectBridge()}
              >
                Disconnect bridge
              </button>
            ) : (
              <button
                type="button"
                className="quiet-button"
                disabled={actionBusy || busy}
                onClick={() => setShowBridge((v) => !v)}
              >
                Remote bridge
              </button>
            ))}
          {active ? (
            <button type="button" className="quiet-button" disabled={busy} onClick={onRelease}>
              Stop session
            </button>
          ) : (
            <button type="button" className="quiet-button" disabled={busy} onClick={onResume}>
              Resume session
            </button>
          )}
        </div>
      </header>
      {showBridge && active && (
        <section className="create-panel" aria-label="Connect remote bridge">
          <form className="create-form" onSubmit={(event) => void connectBridge(event)}>
            <label htmlFor="bridge-host">Hosted server origin (HTTPS)</label>
            <input
              id="bridge-host"
              type="url"
              value={bridgeHost}
              placeholder="https://acpc.example.com"
              onChange={(event) => setBridgeHost(event.currentTarget.value)}
              required
            />
            <label htmlFor="bridge-token">Native JWT</label>
            <input
              id="bridge-token"
              type="password"
              value={bridgeToken}
              onChange={(event) => setBridgeToken(event.currentTarget.value)}
              required
            />
            <button type="submit" disabled={actionBusy}>
              Attach live work
            </button>
          </form>
        </section>
      )}
      <div className="conversation-content">
        <div className="transcript-scroll">
          {workers.length > 0 && (
            <section className="create-panel" aria-label="Fusion workers">
              <strong>Fusion Workers</strong>
              <ul className="nav-list">
                {workers.map((worker) => (
                  <li key={worker.id} className="muted-block">
                    <strong>{worker.title}</strong> [{worker.status}] {worker.summary}
                  </li>
                ))}
              </ul>
            </section>
          )}
          <Transcript events={events} onPreview={setPreview} />
        </div>
        {preview !== null && <ArtifactPane artifact={preview} onClose={() => setPreview(null)} />}
      </div>
      {forms.length > 0 && (
        <section className="permission-prompts" aria-label="Pending forms">
          {forms.map((form) => (
            <article key={form.id} className="permission-card">
              <p className="permission-title">{form.message}</p>
              <input
                type="text"
                aria-label={`Form answer for ${form.message}`}
                value={formInputs[form.id] ?? '{}'}
                onChange={(event) =>
                  setFormInputs((current) => ({
                    ...current,
                    [form.id]: event.currentTarget.value,
                  }))
                }
              />
              <div className="permission-actions">
                <button
                  type="button"
                  disabled={actionBusy}
                  onClick={() => void submitForm(form.id, 'accept')}
                >
                  Submit
                </button>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={actionBusy}
                  onClick={() => void submitForm(form.id, 'decline')}
                >
                  Decline
                </button>
                <button
                  type="button"
                  className="quiet-button"
                  disabled={actionBusy}
                  onClick={() => void submitForm(form.id, 'cancel')}
                >
                  Cancel
                </button>
              </div>
            </article>
          ))}
        </section>
      )}
      {approvals.length > 0 && (
        <section className="permission-prompts" aria-label="Pending approvals">
          {approvals.map((card) => (
            <PermissionPrompt key={card.id} card={card} decide={decidePermission} />
          ))}
        </section>
      )}
      {active && <SecretTurnControls turns={turns} stop={stopTurn} />}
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
            placeholder="Message... (Enter to send, Shift+Enter for newline)"
            onChange={(event) => setDraft(event.currentTarget.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
                event.preventDefault()
                event.currentTarget.form?.requestSubmit()
              }
            }}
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

type WorkerRow = { id: string; title: string; status: string; summary: string }

function projectWorkers(events: Array<Record<string, unknown>>): WorkerRow[] {
  const map = new Map<string, WorkerRow>()
  for (const ev of events) {
    if (ev.kind !== 'orchestration_update' || typeof ev.update !== 'object' || ev.update === null) {
      continue
    }
    const update = ev.update as Record<string, unknown>
    const sessionId = typeof ev.session_id === 'string' ? ev.session_id : 'worker'
    if (update.sessionUpdate === 'subagent_update') {
      const id =
        (typeof update.sessionId === 'string' && update.sessionId) ||
        (typeof update.subagentId === 'string' && update.subagentId) ||
        sessionId
      const title = typeof update.title === 'string' ? update.title : id
      const stateObj =
        typeof update.state === 'object' && update.state !== null
          ? (update.state as Record<string, unknown>)
          : null
      const status =
        (stateObj && typeof stateObj.state === 'string' && stateObj.state) ||
        (typeof update.status === 'string' && update.status) ||
        'running'
      const prev = map.get(id)
      map.set(id, { id, title, status, summary: prev?.summary ?? '' })
    } else if (update.sessionUpdate === 'session_message') {
      const sender =
        typeof update.senderSessionId === 'string' ? update.senderSessionId : sessionId
      const recipient =
        typeof update.recipientSessionId === 'string' ? update.recipientSessionId : sessionId
      const target = map.has(sender) ? sender : recipient
      const content = update.content
      let text = ''
      if (Array.isArray(content) && content.length > 0 && typeof content[0]?.text === 'string') {
        text = content[0].text
      } else if (
        typeof content === 'object' &&
        content !== null &&
        typeof (content as { text?: unknown }).text === 'string'
      ) {
        text = (content as { text: string }).text
      }
      const prev = map.get(target)
      map.set(target, {
        id: target,
        title: prev?.title ?? target,
        status: prev?.status ?? 'active',
        summary: text.slice(0, 120),
      })
    }
  }
  return Array.from(map.values())
}
