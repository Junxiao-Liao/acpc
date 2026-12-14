self.addEventListener('install', () => {
  self.skipWaiting()
})

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim())
})

self.addEventListener('push', (event) => {
  let tag = null
  if (event.data) {
    try {
      const parsed = event.data.json()
      if (parsed && typeof parsed === 'object' && typeof parsed.tag === 'string' && /^acpc-decision-[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/.test(parsed.tag)) {
        tag = parsed.tag
      }
    } catch {}
  }
  if (tag === null) return
  event.waitUntil(
    self.registration.showNotification('acpc', {
      body: 'Open acpc to review this request.',
      tag,
      icon: '/acpc-192.png',
      renotify: true,
    }),
  )
})

let pendingDecision = null

self.addEventListener('message', (event) => {
  if (event.data?.type === 'acpc-decision-request' && pendingDecision !== null && event.source && 'postMessage' in event.source) {
    event.source.postMessage({ type: 'acpc-decision-notification', decisionId: pendingDecision })
    pendingDecision = null
  }
})

self.addEventListener('notificationclick', (event) => {
  event.notification.close()
  const match = /^acpc-decision-([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12})$/.exec(event.notification.tag || '')
  const decisionId = match === null ? null : match[1]
  const payload = { type: 'acpc-decision-notification', decisionId }
  event.waitUntil(
    self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((clients) => {
      for (const client of clients) {
        if ('focus' in client) {
          client.postMessage(payload)
          return client.focus()
        }
      }
      if (self.clients.openWindow) {
        pendingDecision = decisionId
        return self.clients.openWindow('/')
      }
      return undefined
    }),
  )
})
