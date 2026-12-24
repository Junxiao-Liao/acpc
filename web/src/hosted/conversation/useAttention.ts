import { useCallback, useEffect, useRef, useState } from 'react'
import { useHosted } from '../auth/store'
import { fetchAttention, HostedError } from '../catalog/api'
import { subscribeLiveChanges } from '../liveChanges'
import type { AttentionItem } from '../types'

export function useAttention(): {
  items: AttentionItem[]
  stale: boolean
  refresh: () => Promise<AttentionItem[]>
  notificationDecision: string | null
  clearNotificationDecision: () => void
} {
  const setIdentity = useHosted((state) => state.setIdentity)
  const identityEmail = useHosted((state) => state.identity?.email ?? null)
  const [items, setItems] = useState<AttentionItem[]>([])
  const [stale, setStale] = useState(false)
  const [notificationDecision, setNotificationDecision] = useState<string | null>(null)
  const unhealthyRef = useRef(false)
  const timerRef = useRef<number | null>(null)
  const backoffRef = useRef(1000)
  const generationRef = useRef(0)
  const controllerRef = useRef<AbortController | null>(null)

  const refresh = useCallback(async (): Promise<AttentionItem[]> => {
    const generation = generationRef.current
    const signal = controllerRef.current?.signal
    try {
      const next = await fetchAttention(signal)
      if (generation !== generationRef.current || signal?.aborted) return []
      if (!Array.isArray(next)) throw new Error('invalid attention')
      const valid = next.filter(
        (item) => typeof item?.id === 'string' && typeof item.decision_id === 'string',
      )
      setItems(valid)
      setStale(false)
      unhealthyRef.current = false
      backoffRef.current = 1000
      return valid
    } catch (error) {
      if (generation !== generationRef.current || signal?.aborted) return []
      if (error instanceof HostedError && error.status === 401) {
        setIdentity(null)
        return []
      }
      setStale(true)
      unhealthyRef.current = true
      return []
    }
  }, [setIdentity])

  useEffect(() => {
    if (identityEmail === null) return
    generationRef.current += 1
    controllerRef.current?.abort()
    const controller = new AbortController()
    controllerRef.current = controller
    let closed = false
    const scheduleFallback = () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current)
      timerRef.current = window.setTimeout(() => {
        if (!closed && unhealthyRef.current) {
          void refresh().finally(scheduleFallback)
          backoffRef.current = Math.min(15000, backoffRef.current * 2)
        }
      }, backoffRef.current)
    }
    const unsubscribeLive = subscribeLiveChanges((event) => {
      if (event === 'changed' || event === 'open') {
        if (event === 'open') unhealthyRef.current = false
        void refresh()
      } else {
        unhealthyRef.current = true
        scheduleFallback()
      }
    })
    const visible = () => {
      if (document.visibilityState === 'visible') void refresh()
    }
    const message = (event: MessageEvent) => {
      const data = event.data as { type?: unknown; decisionId?: unknown }
      if (data?.type === 'acpc-decision-notification' && typeof data.decisionId === 'string') {
        setNotificationDecision(data.decisionId)
      }
    }
    void refresh()
    void navigator.serviceWorker?.ready
      .then((registration) => {
        registration.active?.postMessage({ type: 'acpc-decision-request' })
      })
      .catch(() => {})
    document.addEventListener('visibilitychange', visible)
    navigator.serviceWorker?.addEventListener('message', message)
    return () => {
      closed = true
      controller.abort()
      if (controllerRef.current === controller) controllerRef.current = null
      unsubscribeLive()
      if (timerRef.current !== null) window.clearTimeout(timerRef.current)
      document.removeEventListener('visibilitychange', visible)
      navigator.serviceWorker?.removeEventListener('message', message)
    }
  }, [identityEmail, refresh])

  return {
    items,
    stale,
    refresh,
    notificationDecision,
    clearNotificationDecision: () => setNotificationDecision(null),
  }
}
