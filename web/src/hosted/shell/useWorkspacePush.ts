import type { RefObject } from 'react'
import { useEffect, useState } from 'react'
import type { ShowMessage } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { pushCapable, resumePush, subscribePush, unsubscribePush } from '../auth/push'
import { fetchVapidKey } from '../catalog/api'

const TEXT = STRINGS.works.hostedWorkspace

type WorkspacePushOptions = {
  lifetime: RefObject<AbortController | null>
  beginPending: () => boolean
  endPending: () => void
  toast: ShowMessage
  setCatalogNotice: (problem: string | null) => void
}

export function useWorkspacePush({
  lifetime,
  beginPending,
  endPending,
  toast,
  setCatalogNotice,
}: WorkspacePushOptions) {
  const [pushAvailable, setPushAvailable] = useState(false)
  const [pushEnabled, setPushEnabled] = useState(false)

  useEffect(() => {
    if (!pushCapable()) return
    const controller = new AbortController()
    const { signal } = controller
    const resume = async () => {
      await fetchVapidKey(signal)
      if (signal.aborted) return
      setPushAvailable(true)
      const resumed = await resumePush(signal)
      if (!signal.aborted && resumed) setPushEnabled(true)
    }
    void resume().catch(() => {})
    return () => controller.abort()
  }, [])

  const togglePush = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      if (pushEnabled) {
        await unsubscribePush(signal)
        setPushEnabled(false)
        toast(TEXT.pushAlertsDisabled)
        return
      }
      const subscribed = await subscribePush(signal)
      setPushEnabled(subscribed)
      if (subscribed) toast(TEXT.pushAlertsEnabled)
      else setCatalogNotice(TEXT.notificationPermissionDenied)
    } catch {
      setCatalogNotice(STRINGS.errors.hosted.updatePushNotifications)
    } finally {
      endPending()
    }
  }

  return { pushAvailable, pushEnabled, togglePush }
}
