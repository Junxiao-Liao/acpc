import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import type { Artifact } from '../hosted/artifacts'
import { ArtifactPane } from '../hosted/ArtifactPane'
import { pendingForms } from '../hosted/formProjection'
import { ModelSearchControl } from '../hosted/ModelSearchControl'
import { PermissionPrompt } from '../hosted/PermissionPrompt'
import type { PermissionDecision } from '../hosted/permissions'
import { pendingPermissions } from '../hosted/permissions'
import { SecretTurnControls } from '../hosted/SecretTurnControls'
import { Composer } from '../features/conversation/Composer'
import { draftKey, getDraft, useDraft } from '../features/conversation/useDraft'
import { Transcript } from '../features/conversation/Transcript'
import { ReadingPane } from '../features/conversation/ReadingPane'
import { DetailsInspector } from '../features/conversation/DetailsInspector'
import { DecisionDock } from '../features/decisions/DecisionDock'
import { projectSecretTurns } from '../hosted/turnProjection'
import { projectWorkers } from '../features/conversation/workers'
import type { ModelSearchResult } from '../hosted/types'
import { UsageBadge } from '../hosted/UsageBadge'
import type { Harness } from './api'
import { replyError } from './api'
import { useLocalEvents } from './useLocalEvents'
import { LocalFormPrompt } from './LocalFormPrompt'

const scrollPositions = new Map<string, number>()
const focusWanted = new Map<string, boolean>()

type Props = {
  id: string
  title?: string
  active: boolean
  busy: boolean
  harnesses: Harness[]
  onResume: () => Promise<boolean>
  onRelease: () => void
  focusDecisionId?: string | null
  onDecisionFocusConsumed?: () => void
}

export function LocalConversation({ id, title, active, busy, harnesses, onResume, onRelease, focusDecisionId = null, onDecisionFocusConsumed }: Props) {
  const { events, liveEvents, rows, ready, failed, canLoadOlder, loadingOlder, atLatest, loadOlder, returnToLatest } = useLocalEvents(id)
  const draftId = draftKey('local', 'session', id)
  const [draft, setDraft] = useDraft(draftId)
  const [preview, setPreview] = useState<Artifact | null>(null)
  const [notice, setNotice] = useState('')
  const [sending, setSending] = useState(false)
  const [actionBusy, setActionBusy] = useState(false)
  const [currentModel, setCurrentModel] = useState<string | undefined>(undefined)
  const [switchTarget, setSwitchTarget] = useState('')
  const [showBridge, setShowBridge] = useState(false)
  const [showDetails, setShowDetails] = useState(false)
  const [showJump, setShowJump] = useState(false)
  const [bridgeHost, setBridgeHost] = useState('')
  const [bridgeToken, setBridgeToken] = useState('')
  const [bridged, setBridged] = useState(false)
  const notifiedIds = useRef<Set<string>>(new Set())
  const scrollRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const restoredRef = useRef(false)
  const prependHeightRef = useRef<number | null>(null)

  const projectedApprovals = useMemo(() => active ? pendingPermissions(liveEvents) : [], [active, liveEvents])
  const projectedForms = useMemo(() => active ? pendingForms(liveEvents) : [], [active, liveEvents])
  const [liveDecisionIds, setLiveDecisionIds] = useState<ReadonlySet<string> | null>(null)
  const turns = useMemo(() => projectSecretTurns(liveEvents), [liveEvents])
  const workers = useMemo(() => projectWorkers(liveEvents), [liveEvents])

  const decisionKey = [...projectedApprovals.map((card) => `p:${card.id}`), ...projectedForms.map((form) => `f:${form.id}`)]
    .sort()
    .join('|')

  useEffect(() => {
    window.dispatchEvent(new Event('acpc-local-decisions'))
  }, [decisionKey])

  useEffect(() => {
    let cancelled = false
    if (!active || decisionKey === '') {
      setLiveDecisionIds(decisionKey === '' ? new Set() : null)
      return
    }
    const api = window.acpcLocal
    if (api === undefined) {
      setLiveDecisionIds(null)
      return
    }
    void (async () => {
      try {
        const reply = await api.decisions(id)
        if (cancelled) return
        if (reply.status !== 200 || reply.data === null) {
          setLiveDecisionIds(null)
          return
        }
        const ids = new Set<string>()
        for (const entry of reply.data) {
          const direct = entry.card?.decision_id
          const nested = entry.card?.card?.decision_id
          if (typeof direct === 'string') ids.add(direct)
          if (typeof nested === 'string') ids.add(nested)
        }
        setLiveDecisionIds(ids)
      } catch {
        if (!cancelled) setLiveDecisionIds(null)
      }
    })()
    return () => {
      cancelled = true
    }
  }, [active, decisionKey, id])

  const approvals = liveDecisionIds === null
    ? []
    : projectedApprovals.filter((card) => liveDecisionIds.has(card.id))
  const forms = liveDecisionIds === null
    ? []
    : projectedForms.filter((form) => liveDecisionIds.has(form.id))

  useEffect(() => {
    restoredRef.current = false
    prependHeightRef.current = null
  }, [draftId])

  useLayoutEffect(() => {
    const region = scrollRef.current
    if (region === null) return
    if (prependHeightRef.current !== null) {
      region.style.scrollBehavior = 'auto'
      region.scrollTop += region.scrollHeight - prependHeightRef.current
      region.style.scrollBehavior = ''
      prependHeightRef.current = null
      return
    }
    if (!restoredRef.current && ready) {
      const saved = scrollPositions.get(draftId)
      if (saved === undefined) {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = region.scrollHeight
        region.style.scrollBehavior = ''
        stickRef.current = true
      } else {
        region.style.scrollBehavior = 'auto'
        region.scrollTop = Math.min(saved, Math.max(0, region.scrollHeight - region.clientHeight))
        region.style.scrollBehavior = ''
        stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
      }
      restoredRef.current = true
      if (focusWanted.get(draftId) === true) document.getElementById('composer-message')?.focus()
      return
    }
    if (stickRef.current) region.scrollTop = region.scrollHeight
  }, [ready, rows, draftId])

  useEffect(() => {
    return () => {
      const region = scrollRef.current
      if (restoredRef.current && region !== null) scrollPositions.set(draftId, region.scrollTop)
      focusWanted.set(draftId, document.activeElement instanceof HTMLElement && document.activeElement.id === 'composer-message')
    }
  }, [draftId])

  const saveScroll = () => {
    const region = scrollRef.current
    if (region === null || !restoredRef.current) return
    scrollPositions.set(draftId, region.scrollTop)
    stickRef.current = region.scrollHeight - region.scrollTop - region.clientHeight < 40
    setShowJump(!stickRef.current)
  }

  const openArtifact = useCallback((artifact: Artifact) => {
    setShowDetails(false)
    setPreview(artifact)
  }, [])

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
      }
  }, [active, id])

  useEffect(() => {
    void refreshControls()
  }, [refreshControls])

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) {
      setBridged(false)
      return
    }
    let cancelled = false
    void api.bridgeStatus(id).then((value) => {
      if (!cancelled) setBridged(value === true)
    }).catch(() => {})
    return () => {
      cancelled = true
    }
  }, [active, id])

  useEffect(() => {
    const api = window.acpcLocal
    if (api === undefined || !active) return
    for (const card of approvals) {
      if (!notifiedIds.current.has(card.id)) {
        notifiedIds.current.add(card.id)
        if (!document.hasFocus()) void api.notify('Approval needed in acpc', 'Open acpc to review this request.')
      }
    }
    for (const form of forms) {
      if (!notifiedIds.current.has(form.id)) {
        notifiedIds.current.add(form.id)
        if (!document.hasFocus()) void api.notify('Form input needed in acpc', 'Open acpc to review this request.')
      }
    }
  }, [active, approvals, forms])

  const send = async (): Promise<boolean> => {
    const api = window.acpcLocal
    const original = draft
    if (api === undefined || sending || busy || original.trim() === '' || original.length > 3000) return false
    setSending(true)
    try {
      if (!active) {
        setNotice('Resuming the saved session before sending…')
        const resumed = await onResume()
        if (!resumed) {
          setNotice('Could not resume the saved session. A new session was not substituted; the draft is preserved.')
          return false
        }
      }
      const reply = await api.prompt(id, original)
      if (reply.status === 202) {
        if (getDraft(draftId) === original) setDraft('')
        setNotice('')
        return true
      }
      setNotice(replyError(reply, 'Could not send the message. Try again.'))
      return false
    } catch {
      setNotice('Could not send the message. Try again.')
      return false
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

  const attention = (
    <>
      {bridged && <span className="work-chip">Bridge live</span>}
      <UsageBadge events={liveEvents} />
    </>
  )
  const actions = (
    <>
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
      <button type="button" className="quiet-button" onClick={() => setShowDetails((value) => !value)}>
        Details
      </button>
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
          Connect
        </button>
      )}
    </>
  )
  const footer = (
    <>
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
      <DecisionDock
        items={[
          ...forms.map((form) => ({
            id: form.id,
            title: form.message,
            origin: 'Local on this device',
            scope: title ?? id.slice(0, 8),
            details: 'Typed form input',
            body: <LocalFormPrompt sessionId={id} pending={form} key={form.id} />,
          })),
          ...approvals.map((card) => ({
            id: card.id,
            title: card.title,
            origin: 'Local on this device',
            scope: title ?? id.slice(0, 8),
            details: 'Permission request',
            body: <PermissionPrompt key={card.id} card={card} decide={decidePermission} />,
          })),
        ]}
        focusDecisionId={focusDecisionId}
        onFocusConsumed={onDecisionFocusConsumed}
      />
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
      <Composer
        draft={draft}
        setDraft={setDraft}
        sending={sending}
        disabled={busy}
        placeholder={active ? 'Message…' : 'Type to resume and send…'}
        onSend={() => {
          stickRef.current = true
          return send()
        }}
      />
    </>
  )

  return (
    <ReadingPane
      title={title ?? id.slice(0, 8)}
      label="Local on this device"
      attention={attention}
      actions={actions}
      scrollRef={scrollRef}
      onScroll={saveScroll}
      inspector={
        preview !== null ? (
          <ArtifactPane artifact={preview} onClose={() => setPreview(null)} />
        ) : showDetails ? (
          <DetailsInspector events={liveEvents} workers={workers} onClose={() => setShowDetails(false)} />
        ) : undefined
      }
      footer={footer}
    >
      {canLoadOlder && (
        <p className="conversation-notice">
          <button type="button" className="quiet-button" disabled={loadingOlder} onClick={() => {
            prependHeightRef.current = scrollRef.current?.scrollHeight ?? null
            loadOlder()
          }}>
            {loadingOlder ? 'Loading older history...' : 'Load older history'}
          </button>
        </p>
      )}
      <Transcript events={events} rows={rows} onPreview={openArtifact} />
      {(showJump || !atLatest) && (
        <button
          type="button"
          className="jump-latest"
          onClick={() => {
            returnToLatest()
            stickRef.current = true
            if (scrollRef.current !== null) scrollRef.current.scrollTop = scrollRef.current.scrollHeight
            setShowJump(false)
          }}
        >
          {atLatest ? "Jump to latest" : "Return to latest"}
        </button>
      )}
    </ReadingPane>
  )
}
