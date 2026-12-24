import type { Dispatch, RefObject, SetStateAction } from 'react'
import { useEffect, useState } from 'react'
import { STRINGS } from '../../strings'
import { pushCapable, subscribePush, unsubscribePush } from '../auth/push'
import { fetchVapidKey } from '../catalog/api'

type WorkspacePushOptions = {
  lifetime: RefObject<AbortController | null>
  beginPending: () => boolean
  endPending: () => void
  setCatalogNotice: Dispatch<SetStateAction<string | null>>
}

export function useWorkspacePush({
  lifetime,
  beginPending,
  endPending,
  setCatalogNotice,
}: WorkspacePushOptions) {
  const [pushAvailable, setPushAvailable] = useState(false)
  const [pushEnabled, setPushEnabled] = useState(false)

  useEffect(() => {
    if (!pushCapable()) return
    const controller = new AbortController()
    void fetchVapidKey(controller.signal)
      .then(() => {
        if (!controller.signal.aborted) setPushAvailable(true)
      })
      .catch(() => {})
    return () => controller.abort()
  }, [])

  const togglePush = async () => {
    const signal = lifetime.current?.signal
    if (signal === undefined || signal.aborted || !beginPending()) return
    try {
      if (pushEnabled) {
        await unsubscribePush(signal)
        setPushEnabled(false)
        setCatalogNotice(STRINGS.works.hostedWorkspace.pushAlertsDisabled)
      } else {
        const subscribed = await subscribePush(signal)
        setPushEnabled(subscribed)
        setCatalogNotice(
          subscribed
            ? STRINGS.works.hostedWorkspace.pushAlertsEnabled
            : STRINGS.works.hostedWorkspace.notificationPermissionDenied,
        )
      }
    } catch {
      setCatalogNotice(STRINGS.errors.hosted.updatePushNotifications)
    } finally {
      endPending()
    }
  }

  return { pushAvailable, pushEnabled, togglePush }
}
