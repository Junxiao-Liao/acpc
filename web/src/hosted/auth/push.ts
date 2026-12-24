import { fetchVapidKey, registerPushSubscription, unregisterPushSubscription } from '../catalog/api'

function decodeBase64Url(input: string): Uint8Array<ArrayBuffer> {
  const normalized = input.replace(/-/g, '+').replace(/_/g, '/')
  const padding = '='.repeat((4 - (normalized.length % 4)) % 4)
  const raw = atob(normalized + padding)
  const buffer = new ArrayBuffer(raw.length)
  const out = new Uint8Array(buffer)
  for (let i = 0; i < raw.length; i += 1) {
    out[i] = raw.charCodeAt(i)
  }
  return out
}

function encodeBase64Url(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer)
  let binary = ''
  for (let i = 0; i < bytes.length; i += 1) {
    binary += String.fromCharCode(bytes[i])
  }
  return btoa(binary).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '')
}

export function pushCapable(): boolean {
  return (
    typeof window !== 'undefined' &&
    'serviceWorker' in navigator &&
    'PushManager' in window &&
    'Notification' in window
  )
}

export async function subscribePush(signal?: AbortSignal): Promise<boolean> {
  if (!pushCapable()) return false
  const permission = await Notification.requestPermission()
  if (permission !== 'granted') return false
  const { public_key } = await fetchVapidKey(signal)
  const registration = await navigator.serviceWorker.register('/sw.js', { scope: '/' })
  const existing = await registration.pushManager.getSubscription()
  const sub =
    existing ??
    (await registration.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: decodeBase64Url(public_key),
    }))
  const p256dh = sub.getKey('p256dh')
  const auth = sub.getKey('auth')
  if (p256dh === null || auth === null) return false
  await registerPushSubscription(
    {
      endpoint: sub.endpoint,
      keys: {
        p256dh: encodeBase64Url(p256dh),
        auth: encodeBase64Url(auth),
      },
    },
    signal,
  )
  return true
}

export async function unsubscribePush(signal?: AbortSignal): Promise<void> {
  if (!pushCapable()) return
  const registration = await navigator.serviceWorker.getRegistration('/sw.js')
  const sub = await registration?.pushManager.getSubscription()
  if (!sub) return
  await unregisterPushSubscription(sub.endpoint, signal).catch(() => {})
  await sub.unsubscribe().catch(() => {})
}
