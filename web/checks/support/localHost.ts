import type { Page } from '@playwright/test'

type SentEvent = { logical_session_id: string; seq: number }

type Follower = { id: string; onEvent: (event: SentEvent) => void }

type WatchedWindow = {
  acpcLocal: Record<string, unknown>
  hostCalls: unknown[][]
  sentEvents: SentEvent[]
  followers: Set<Follower>
}

export async function watchLocalHost(page: Page) {
  await page.evaluate(() => {
    const watched = window as unknown as WatchedWindow
    watched.hostCalls = []
    watched.sentEvents = []
    watched.followers = new Set()
    watched.acpcLocal.subscribeSession = (
      id: string,
      after: number,
      onEvent: Follower['onEvent'],
    ) => {
      const follower = { id, onEvent }
      const missed = watched.sentEvents.filter(
        (event) => event.logical_session_id === id && (event.seq === 0 || event.seq > after),
      )
      watched.followers.add(follower)
      queueMicrotask(() => {
        for (const event of missed) if (watched.followers.has(follower)) onEvent(event)
      })
      return () => watched.followers.delete(follower)
    }
  })
  return {
    replyWith: (name: string, data: unknown, status = 200) =>
      page.evaluate(
        ([call, reply, code]) => {
          const watched = window as unknown as WatchedWindow
          watched.acpcLocal[call as string] = (...values: unknown[]) => {
            watched.hostCalls.push([call, ...values])
            return Promise.resolve({ status: code, data: reply })
          }
        },
        [name, data, status],
      ),
    callsOf: (name: string) =>
      page.evaluate(
        (call) =>
          (window as unknown as WatchedWindow).hostCalls
            .filter(([called]) => called === call)
            .map(([, ...values]) => values),
        name,
      ),
    send: (events: SentEvent[]) =>
      page.evaluate((sent) => {
        const { sentEvents, followers } = window as unknown as WatchedWindow
        for (const event of sent) {
          sentEvents.push(event)
          for (const { id, onEvent } of [...followers])
            if (id === event.logical_session_id) onEvent(event)
        }
      }, events),
  }
}
