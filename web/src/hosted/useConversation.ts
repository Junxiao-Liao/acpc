import { useCallback, useEffect, useRef, useState } from 'react'

import { closeSecret, conversationPath, fetchEvents, cancelSecretTurn, resolveSecretPermission, session, submitCloud, submitSecret, HostedError } from './api'
import type { PermissionDecision } from './permissions'
import { useHosted } from './store'
import type { Conversation, SessionEvent } from './types'

export type ConversationView = {
  events: SessionEvent[]
  ready: boolean
  notice: string | null
  closed: boolean
  sending: boolean
  closing: boolean
  send: (text: string) => Promise<boolean>
  closeChat: () => Promise<void>
  decidePermission: (decisionId: string, decision: PermissionDecision) => Promise<boolean>
  stopTurn: (turnId: string) => Promise<boolean>
}

export function useConversation(selection: Conversation, onClosed: (id: string) => void): ConversationView {
  const setIdentity = useHosted((state) => state.setIdentity)
  const [events, setEvents] = useState<SessionEvent[]>([])
  const [ready, setReady] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [closed, setClosed] = useState(false)
  const [sending, setSending] = useState(false)
  const [closing, setClosing] = useState(false)
  const eventsRef = useRef<SessionEvent[]>([])
  const cursorRef = useRef(0)
  const readyRef = useRef(false)
  const sendingRef = useRef(false)
  const streamRef = useRef<EventSource | null>(null)
  const probeRef = useRef({ at: 0, active: false })
  const lifetimeRef = useRef<AbortController | null>(null)
  const kind = selection.kind
  const id = selection.id

  useEffect(() => {
    const controller = new AbortController()
    lifetimeRef.current = controller
    eventsRef.current = []
    cursorRef.current = 0
    readyRef.current = false
    probeRef.current = { at: 0, active: false }
    setEvents([])
    setReady(false)
    setNotice(null)
    setClosed(false)
    let retryTimer: number | null = null
    let reattachTimer: number | null = null

    const alive = () => !controller.signal.aborted

    const apply = (event: SessionEvent): 'applied' | 'stale' | 'gap' => {
      if (typeof event !== 'object' || event === null) return 'stale'
      if (event.logical_session_id !== id) return 'stale'
      if (!Number.isSafeInteger(event.seq) || event.seq <= 0) return 'stale'
      if (event.seq <= cursorRef.current) return 'stale'
      if (event.seq !== cursorRef.current + 1) return 'gap'
      cursorRef.current = event.seq
      eventsRef.current = [...eventsRef.current, event]
      if (alive()) setEvents(eventsRef.current)
      return 'applied'
    }

    const markClosed = () => {
      if (!alive()) return
      if (retryTimer !== null) window.clearTimeout(retryTimer)
      if (reattachTimer !== null) window.clearTimeout(reattachTimer)
      retryTimer = null
      reattachTimer = null
      streamRef.current?.close()
      streamRef.current = null
      eventsRef.current = []
      setEvents([])
      setClosed(true)
      setReady(false)
      readyRef.current = false
      setNotice('Secret chat closed.')
    }

    const probe = () => {
      const now = Date.now()
      if (probeRef.current.active || now - probeRef.current.at < 1000) return
      probeRef.current = { at: now, active: true }
      const checks: Promise<unknown>[] = [
        session(controller.signal).catch((error: unknown) => {
          if (!alive()) return
          if (error instanceof HostedError && error.status === 401) setIdentity(null)
        }),
      ]
      if (kind === 'secret') {
        checks.push(
          fetchEvents({ kind, id }, cursorRef.current, controller.signal).catch((error: unknown) => {
            if (!alive()) return
            if (error instanceof HostedError && error.status === 404) markClosed()
          }),
        )
      }
      void Promise.allSettled(checks).finally(() => {
        if (alive()) probeRef.current.active = false
      })
    }

    const attach = async (): Promise<void> => {
      for (;;) {
        let page: SessionEvent[]
        try {
          page = await fetchEvents({ kind, id }, cursorRef.current, controller.signal)
        } catch (error) {
          if (!alive()) return
          if (error instanceof HostedError && error.status === 401) {
            setIdentity(null)
            return
          }
          if (error instanceof HostedError && error.status === 404) {
            if (kind === 'secret') {
              markClosed()
            } else {
              setNotice('Conversation unavailable.')
            }
            return
          }
          setNotice((current) => (current === null || current === 'Reconnecting' ? 'Reconnecting' : current))
          retryTimer = window.setTimeout(() => {
            retryTimer = null
            if (alive()) void attach()
          }, 2000)
          return
        }
        if (!alive()) return
        if (!Array.isArray(page)) {
          readyRef.current = false
          setReady(false)
          setNotice('Could not read the conversation.')
          return
        }
        const before = cursorRef.current
        let gap = false
        for (const event of page) {
          if (apply(event) === 'gap') {
            gap = true
            break
          }
        }
        if (gap || (page.length >= 96 && before === cursorRef.current)) {
          readyRef.current = false
          setReady(false)
          setNotice('Could not read the conversation.')
          return
        }
        if (page.length < 96) break
      }
      if (!alive()) return
      readyRef.current = true
      setReady(true)
      setNotice(null)
      openStream()
    }

    const openStream = () => {
      if (!alive()) return
      const stream = new EventSource(`${conversationPath({ kind, id })}/stream?after_seq=${cursorRef.current}`)
      streamRef.current = stream
      stream.addEventListener('session_event', (frame) => {
        if (!alive()) return
        let parsed: SessionEvent
        try {
          parsed = JSON.parse((frame as MessageEvent).data as string) as SessionEvent
        } catch {
          return
        }
        if (apply(parsed) === 'gap') {
          stream.close()
          if (streamRef.current === stream) streamRef.current = null
          readyRef.current = false
          setReady(false)
          void attach()
        }
      })
      stream.onopen = () => {
        if (!alive()) return
        setNotice((current) => (current === 'Reconnecting' ? null : current))
      }
      stream.onerror = () => {
        if (!alive() || streamRef.current !== stream) return
        setNotice((current) => (current === null || current === 'Reconnecting' ? 'Reconnecting' : current))
        probe()
        if (stream.readyState === EventSource.CLOSED) {
          if (streamRef.current === stream) streamRef.current = null
          if (reattachTimer !== null) window.clearTimeout(reattachTimer)
          reattachTimer = window.setTimeout(() => {
            reattachTimer = null
            if (alive()) void attach()
          }, 2000)
        }
      }
    }

    void attach()

    return () => {
      lifetimeRef.current = null
      controller.abort()
      if (retryTimer !== null) window.clearTimeout(retryTimer)
      if (reattachTimer !== null) window.clearTimeout(reattachTimer)
      streamRef.current?.close()
      streamRef.current = null
    }
  }, [kind, id, setIdentity])

  const send = useCallback(
    async (text: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || !readyRef.current || sendingRef.current || closed) return false
      sendingRef.current = true
      setSending(true)
      try {
        if (kind === 'cloud') {
          const batch = await submitCloud(id, text, cursorRef.current, signal)
          if (signal.aborted) return false
          if (Array.isArray(batch)) {
            let changed = false
            for (const event of batch) {
              if (typeof event !== 'object' || event === null) continue
              if (event.logical_session_id !== id) continue
              if (!Number.isSafeInteger(event.seq) || event.seq !== cursorRef.current + 1) continue
              cursorRef.current = event.seq
              eventsRef.current = [...eventsRef.current, event]
              changed = true
            }
            if (changed) setEvents(eventsRef.current)
          }
        } else {
          await submitSecret(id, text, signal)
        }
        if (signal.aborted) return false
        setNotice(null)
        return true
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError) {
          if (error.status === 401) setIdentity(null)
          else if (error.status === 409) setNotice('Another turn is running or the conversation changed. Wait for the latest reply, then try again.')
          else if (error.status === 503) setNotice('Hosted runtime unavailable.')
          else setNotice('Send failed.')
        } else {
          setNotice('Send failed.')
        }
        return false
      } finally {
        sendingRef.current = false
        if (!signal.aborted) setSending(false)
      }
    },
    [kind, id, setIdentity, closed],
  )

  const closeChat = useCallback(async () => {
    const signal = lifetimeRef.current?.signal
    if (signal === undefined || signal.aborted || kind !== 'secret' || closing) return
    setClosing(true)
    try {
      await closeSecret(id, signal)
      if (!signal.aborted && useHosted.getState().active?.id === id) onClosed(id)
    } catch (error) {
      if (signal.aborted) return
      if (error instanceof HostedError && error.status === 404) {
        if (useHosted.getState().active?.id === id) onClosed(id)
      } else if (error instanceof HostedError && error.status === 401) {
        setIdentity(null)
      } else {
        setNotice('Close failed.')
      }
    } finally {
      if (!signal.aborted) setClosing(false)
    }
  }, [kind, id, closing, onClosed, setIdentity])

  const decidePermission = useCallback(
    async (decisionId: string, decision: PermissionDecision): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || kind !== 'secret') return false
      try {
        const { status } = await resolveSecretPermission(id, decisionId, decision, signal)
        if (signal.aborted) return false
        if (status === 'resolved' || status === 'already_resolved') return true
        setNotice(status === 'unknown' ? 'This approval is no longer available.' : 'This approval option was not accepted.')
        return false
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 404 && useHosted.getState().active?.id === id) onClosed(id)
        else setNotice('Could not send the approval decision.')
        return false
      }
    },
    [closed, id, kind, onClosed, setIdentity],
  )

  const stopTurn = useCallback(
    async (turnId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || kind !== 'secret') return false
      try {
        const { requested } = await cancelSecretTurn(id, turnId, signal)
        if (signal.aborted) return false
        if (requested === true) return true
        setNotice('No stop was recorded for this reply.')
      } catch (error) {
        if (signal.aborted) return false
        if (error instanceof HostedError && error.status === 401) setIdentity(null)
        else if (error instanceof HostedError && error.status === 404 && useHosted.getState().active?.id === id) onClosed(id)
        else setNotice('Could not stop the reply.')
      }
      return false
    },
    [closed, id, kind, onClosed, setIdentity],
  )

  return { events, ready, notice, closed, sending, closing, send, closeChat, decidePermission, stopTurn }
}
