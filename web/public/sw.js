self.addEventListener('install', () => {
  self.skipWaiting()
})

self.addEventListener('activate', (event) => {
  event.waitUntil(self.clients.claim())
})

self.addEventListener('push', (event) => {
  let payload = { title: 'acpc', body: 'Action required in acpc.', tag: 'acpc-approval' }
  if (event.data) {
    try {
      const parsed = event.data.json()
      if (parsed && typeof parsed === 'object') {
        payload = {
          title: typeof parsed.title === 'string' && parsed.title !== '' ? parsed.title : payload.title,
          body: typeof parsed.body === 'string' && parsed.body !== '' ? parsed.body : payload.body,
          tag: typeof parsed.tag === 'string' && parsed.tag !== '' ? parsed.tag : payload.tag,
        }
      }
    } catch {
      const text = event.data.text()
      if (text) payload.body = text
    }
  }
  event.waitUntil(
    self.registration.showNotification(payload.title, {
      body: payload.body,
      tag: payload.tag,
      icon: '/acpc-192.png',
      renotify: true,
    }),
  )
})

self.addEventListener('notificationclick', (event) => {
  event.notification.close()
  event.waitUntil(
    self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((clients) => {
      for (const client of clients) {
        if ('focus' in client) return client.focus()
      }
      if (self.clients.openWindow) return self.clients.openWindow('/')
      return undefined
    }),
  )
})
