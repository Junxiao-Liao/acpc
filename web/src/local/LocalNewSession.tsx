import { useEffect, useRef, useState } from 'react'

import { Composer } from '../features/conversation/composer/Composer'
import { clearDraftIfUnchanged, draftKey, getDraft, moveDraft, useDraft, writeDraft } from '../features/conversation/useDraft'
import { errorMessage, requireData, requireSuccess } from './api'
import { STRINGS } from '../strings'

export function LocalNewSession({
  harness,
  busy,
  onStarted,
  onRefresh,
  onNotice,
}: {
  harness: string
  busy: boolean
  onStarted: (id: string) => void
  onRefresh: () => Promise<void>
  onNotice?: (message: string) => void
}) {
  const key = draftKey('local', 'new-session', harness)
  const [draft, setDraft] = useDraft(key)
  const [sending, setSending] = useState(false)
  const [notice, setNotice] = useState('')
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [harness])

  const send = async (): Promise<boolean> => {
    const api = window.acpcLocal
    const original = draft
    if (api === undefined || sending || busy || harness === '' || original.trim() === '') return false
    setSending(true)
    setNotice('')
    let created: { id: string }
    try {
      created = requireData(requireSuccess(await api.create(harness)))
      if (!mountedRef.current) return false
    } catch (error) {
      setNotice(errorMessage(error, STRINGS.errors.local.startSessionDraftPreserved))
      setSending(false)
      return false
    }
    const sessionKey = draftKey('local', 'session', created.id)
    const finish = (accepted: boolean, message: string | null): boolean => {
      const current = getDraft(key)
      if (accepted) {
        if (current === original) clearDraftIfUnchanged(key, original)
        else {
          if (current !== '') moveDraft(key, sessionKey)
          clearDraftIfUnchanged(key, current)
        }
      } else {
        if (current !== '') moveDraft(key, sessionKey)
        else if (original !== '') writeDraft(sessionKey, original)
        clearDraftIfUnchanged(key, current)
      }
      if (!mountedRef.current) return false
      if (message !== null) onNotice?.(message)
      onStarted(created.id)
      void onRefresh()
      setSending(false)
      return accepted
    }
    try {
      const reply = await api.prompt(created.id, original)
      if (reply.status !== 202) {
        return finish(false, errorMessage(reply, STRINGS.works.localNewSession.firstMessageRejected))
      }
    } catch {
      return finish(false, STRINGS.works.localNewSession.firstMessageUncertain)
    }
    return finish(true, null)
  }

  return (
    <section className="conversation new-local-session" aria-label={STRINGS.works.localNewSession.ariaLabel}>
      <header className="conversation-header">
        <div className="conversation-title-group">
          <h2>{STRINGS.works.localNewSession.title}</h2>
          <span className="destination-label">{STRINGS.works.localNewSession.origin(harness)}</span>
        </div>
      </header>
      <div className="new-chat-copy">
        <p>{STRINGS.works.localNewSession.explanation}</p>
      </div>
      {notice !== '' && <p role="status" className="conversation-notice">{notice}</p>}
      <Composer
        draft={draft}
        setDraft={setDraft}
        sending={sending}
        disabled={busy || harness === ''}
        placeholder={STRINGS.works.localNewSession.placeholder}
        onSend={send}
      />
    </section>
  )
}
