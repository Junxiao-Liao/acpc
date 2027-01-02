import { expect, type Page } from '@playwright/test'
import { mockApi } from '../../support/api'
import { test } from '../../support/test'

const FIRST_KEY = 'AQID'
const NEXT_KEY = 'BAUG'

async function subscribeInBrowser(page: Page) {
  await page.addInitScript(() => {
    const STORED = 'check:push-key'
    const encoded = (buffer: BufferSource) =>
      btoa(String.fromCharCode(...new Uint8Array(buffer as ArrayBuffer)))
    const subscription = (key: string) => ({
      endpoint: `https://push.example.test/${key}`,
      options: { applicationServerKey: Uint8Array.from(atob(key), (c) => c.charCodeAt(0)).buffer },
      getKey: () => new Uint8Array([1, 2, 3]).buffer,
      unsubscribe: async () => {
        localStorage.removeItem(STORED)
        return true
      },
    })
    const registration = {
      pushManager: {
        getSubscription: async () => {
          const key = localStorage.getItem(STORED)
          return key === null ? null : subscription(key)
        },
        subscribe: async ({ applicationServerKey }: { applicationServerKey: BufferSource }) => {
          localStorage.setItem(STORED, encoded(applicationServerKey))
          return subscription(encoded(applicationServerKey))
        },
      },
    }
    Object.defineProperty(Notification, 'permission', { get: () => 'granted' })
    Notification.requestPermission = async () => 'granted'
    navigator.serviceWorker.register = async () => registration as never
    navigator.serviceWorker.getRegistration = async () => registration as never
  })
}

test('notifications stay on after a reload and after a new key of the server', async ({ page }) => {
  let key = FIRST_KEY
  const known: string[] = []
  await subscribeInBrowser(page)
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/push/vapid-key') return route.fulfill({ json: { public_key: key } })
    if (url.pathname !== '/api/push/subscribe') return undefined
    known.push(`${request.method()} ${String(request.postDataJSON().endpoint).slice(-4)}`)
    return route.fulfill({ status: request.method() === 'POST' ? 201 : 204 })
  })
  const notifications = page.getByRole('switch', { name: 'Notifications' })
  await page.goto('/#/settings')
  await expect(notifications).not.toBeChecked()
  expect(known).toEqual([])
  await notifications.click()
  await expect(notifications).toBeChecked()

  await page.reload()
  await expect(notifications).toBeChecked()
  await expect.poll(() => known).toEqual([`POST ${FIRST_KEY}`, `POST ${FIRST_KEY}`])

  key = NEXT_KEY
  await page.reload()
  await expect(notifications).toBeChecked()
  await expect.poll(() => known.at(-1)).toBe(`POST ${NEXT_KEY}`)

  await notifications.click()
  await expect(notifications).not.toBeChecked()
  await expect.poll(() => known.at(-1)).toBe(`DELETE ${NEXT_KEY}`)
  await page.reload()
  await expect(page.getByText('Notifications', { exact: true }).first()).toBeVisible()
  await expect(notifications).not.toBeChecked()
})
