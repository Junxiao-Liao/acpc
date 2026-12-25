import type { Page, Request, Route } from '@playwright/test'

export type ApiHandler = (
  url: URL,
  route: Route,
  request: Request,
) => Promise<void> | undefined | false

export type SessionEventRecord = { logical_session_id: string; seq: number }

const EMPTY_LISTS = new Set([
  '/api/works',
  '/api/attention',
  '/api/cloud/projects',
  '/api/cloud/chats',
])

export function sessionEvent(
  id: string,
  seq: number,
  value: Record<string, unknown>,
): SessionEventRecord {
  return { logical_session_id: id, seq, ...value }
}

export function answer(text: string) {
  return {
    kind: 'agent_update',
    update: {
      sessionUpdate: 'agent_message',
      messageId: `m-${text}`,
      content: [{ type: 'text', text }],
    },
  }
}

const RARELY = 60_000

export function eventStream(events: readonly SessionEventRecord[] = [], retry = RARELY) {
  const frames = events.map(
    (event) => `id: ${event.seq}\nevent: session_event\ndata: ${JSON.stringify(event)}\n\n`,
  )
  return {
    contentType: 'text/event-stream',
    body: `retry: ${retry}\n${frames.length === 0 ? ': heartbeat\n\n' : frames.join('')}`,
  }
}

export function eventsAfter<Event extends { seq: number }>(url: URL, events: readonly Event[]) {
  const after = Number(url.searchParams.get('after_seq') ?? 0)
  return events.filter(({ seq }) => seq > after)
}

export async function mockApi(page: Page, handle: ApiHandler) {
  await page.route('**/api/**', async (route) => {
    const request = route.request()
    const url = new URL(request.url())
    const handled = handle(url, route, request)
    if (handled !== undefined && handled !== false) return handled
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (request.method() === 'GET' && EMPTY_LISTS.has(url.pathname))
      return route.fulfill({ json: [] })
    if (url.pathname.endsWith('/changes') || /\/(?:stream|preview)$/.test(url.pathname))
      return route.fulfill(eventStream())
    return route.fulfill({ status: 404, body: 'not found' })
  })
}

export async function mockTemporaryChat(
  page: Page,
  id: string,
  events: () => readonly SessionEventRecord[],
  stream?: (route: Route) => Promise<void>,
) {
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/secret-chats' && request.method() === 'POST')
      return route.fulfill({ json: { id } })
    if (url.pathname === `/api/secret-chats/${id}/events`)
      return route.fulfill({ json: eventsAfter(url, events()) })
    if (url.pathname === `/api/secret-chats/${id}/stream`) return stream?.(route)
    return undefined
  })
}
