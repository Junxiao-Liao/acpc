import type { Page } from '@playwright/test'

type WatchedWindow = {
  acpcLocal: Record<string, unknown>
  hostCalls: unknown[][]
  sendEvent: (event: unknown) => void
}

export async function watchLocalHost(page: Page) {
  await page.evaluate(() => {
    const watched = window as unknown as WatchedWindow
    watched.hostCalls = []
    watched.acpcLocal.subscribeSession = (
      _id: string,
      _after: number,
      onEvent: (event: unknown) => void,
    ) => {
      watched.sendEvent = onEvent
      return () => {}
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
    send: (events: unknown[]) =>
      page.evaluate((sent) => {
        const { sendEvent } = window as unknown as WatchedWindow
        for (const event of sent) sendEvent(event)
      }, events),
  }
}
