import { expect, type Page, type Route } from '@playwright/test'

import { answer, eventsAfter, mockApi, type SessionEventRecord, sessionEvent } from './api'

export type Attempt = {
  status: string
  request_id?: string
  turn_id?: string
  head?: number
  error?: string
  prompt?: string
  start?: number
  text?: string
  research?: { depth: string }
  events_start?: number
  events?: readonly Record<string, unknown>[]
}

type SentPrompt = {
  text: string
  after_seq: number
  request_id: string
  research?: { depth: string }
}

type WatchedWindow = {
  previewStreams: Set<EventTarget>
  catalogStreams: Set<EventTarget>
  firstPreview?: Attempt
}

const askedFor = (id: string, seq: number, text: string, turn: string) =>
  sessionEvent(id, seq, { kind: 'prompt_submitted', text, turn_id: turn })

export function savedTurn(
  id: string,
  first: number,
  { turn, asked, answered }: { turn: string; asked: string; answered: string },
  end: Record<string, unknown> = { kind: 'prompt_finished' },
): SessionEventRecord[] {
  return [
    askedFor(id, first, asked, turn),
    sessionEvent(id, first + 1, { ...answer(answered), turn_id: turn }),
    sessionEvent(id, first + 2, { ...end, turn_id: turn }),
  ]
}

const withoutText = (attempt: Attempt): Attempt => ({
  ...attempt,
  text: undefined,
  start: undefined,
  prompt: undefined,
})

const history = (id: string, events: readonly SessionEventRecord[]) => ({
  version: 1,
  logical_session_id: id,
  head: events.length,
  floor: 1,
  before: null,
  state: [],
  events,
})

async function replaceEventStreams(page: Page) {
  await page.addInitScript(() => {
    const watched = window as unknown as WatchedWindow
    watched.previewStreams = new Set()
    watched.catalogStreams = new Set()
    window.EventSource = class extends EventTarget {
      readyState = 1
      constructor(address: string) {
        super()
        if (address === '/api/cloud/catalog/changes') watched.catalogStreams.add(this)
        if (!address.endsWith('/preview')) return
        setTimeout(() => {
          if (this.readyState === 2) return
          watched.previewStreams.add(this)
          const first = watched.firstPreview ?? { status: 'idle' }
          this.dispatchEvent(new MessageEvent('preview', { data: JSON.stringify(first) }))
        })
      }
      close() {
        this.readyState = 2
        watched.previewStreams.delete(this)
        watched.catalogStreams.delete(this)
      }
    } as unknown as typeof EventSource
  })
}

export async function watchCloudChat(
  page: Page,
  { id, title, events = [] }: { id: string; title: string; events?: SessionEventRecord[] },
) {
  const chat = {
    events,
    attempt: null as Attempt | null,
    listed: true,
    sent: [] as SentPrompt[],
    cancelled: [] as string[],
    acceptPrompt: (prompt: SentPrompt, route: Route): Promise<void> => {
      chat.attempt = {
        status: 'starting',
        request_id: prompt.request_id,
        turn_id: `turn-${chat.sent.length}`,
        head: prompt.after_seq,
      }
      return route.fulfill({ status: 202, json: chat.attempt })
    },
    answerAttempt: (route: Route): Promise<void> =>
      chat.attempt === null
        ? route.fulfill({ status: 404, body: 'unknown attempt' })
        : route.fulfill({ json: chat.attempt }),
    answerDelete: (route: Route): Promise<void> => route.fulfill({ status: 204 }),
  }
  const address = `/api/cloud/chats/${id}`
  await replaceEventStreams(page)
  const listed = () => (chat.listed ? [{ id, title, project_id: null, created_at_ms: 1 }] : [])
  const answers: Record<string, (route: Route, url: URL) => Promise<void>> = {
    'GET /api/cloud/chats': (route) => route.fulfill({ json: listed() }),
    'POST /api/cloud/chats': (route) => {
      chat.listed = true
      return route.fulfill({ status: 201, json: { id, title } })
    },
    [`DELETE ${address}`]: (route) => chat.answerDelete(route),
    [`GET ${address}/history`]: (route) => route.fulfill({ json: history(id, chat.events) }),
    [`GET ${address}/events`]: (route, url) =>
      route.fulfill({ json: eventsAfter(url, chat.events) }),
    [`GET ${address}/attempt`]: (route) => chat.answerAttempt(route),
    [`POST ${address}/prompts`]: (route) => {
      const prompt = route.request().postDataJSON() as SentPrompt
      chat.sent.push(prompt)
      return chat.acceptPrompt(prompt, route)
    },
  }
  await mockApi(page, (url, route, request) => {
    const cancelled = new RegExp(`^${address}/attempts/([^/]+)/cancel$`).exec(url.pathname)
    if (cancelled === null) return answers[`${request.method()} ${url.pathname}`]?.(route, url)
    chat.cancelled.push(cancelled[1])
    return route.fulfill({ status: 204 })
  })
  return Object.assign(chat, {
    openWith: (first: Attempt) => {
      chat.attempt = withoutText(first)
      return page.addInitScript((attempt) => {
        ;(window as unknown as WatchedWindow).firstPreview = attempt
      }, first)
    },
    messagesArrived: (count: number) =>
      expect.poll(() => chat.sent.length, { message: 'messages that arrived' }).toBe(count),
    show: async (attempt: Attempt) => {
      chat.attempt = withoutText(attempt)
      await page.evaluate((shown) => {
        const watched = window as unknown as WatchedWindow
        const before = watched.firstPreview
        const textBefore = before?.text ?? ''
        const startsAgain = shown.start === undefined || shown.start === 0
        if (startsAgain || shown.start === textBefore.length)
          watched.firstPreview = {
            ...before,
            ...shown,
            start: 0,
            text: startsAgain ? (shown.text ?? textBefore) : textBefore + (shown.text ?? ''),
          }
        for (const stream of [...watched.previewStreams])
          stream.dispatchEvent(new MessageEvent('preview', { data: JSON.stringify(shown) }))
      }, attempt)
    },
    changeCatalog: async () => {
      await page.waitForFunction(() => (window as unknown as WatchedWindow).catalogStreams.size > 0)
      await page.evaluate(() => {
        const watched = window as unknown as WatchedWindow
        for (const stream of watched.catalogStreams)
          stream.dispatchEvent(new MessageEvent('catalog_changed'))
      })
    },
    restartFrom: (first: Attempt) =>
      page.evaluate((attempt) => {
        ;(window as unknown as WatchedWindow).firstPreview = attempt
      }, first),
  })
}
