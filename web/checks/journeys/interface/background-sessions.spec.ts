import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { test } from '../../support/test'

type Call = unknown[]
type Subscription = {
  id: string
  after: number
  onEvent: (event: unknown) => void
  onEnd: () => void
}
type LocalWindow = {
  acpcLocal: Record<string, unknown>
  notified: Call[]
  subscriptions: Subscription[]
}

const sidebar = (page: Page) => page.getByRole('navigation', { name: 'Conversations' })

test('a session in the background is followed again after its stream has ended', async ({
  page,
}) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.question}`)
  await expect(
    page.getByRole('list', { name: 'Transcript' }).getByRole('listitem').first(),
  ).toBeVisible()
  await page.evaluate(() => {
    const local = window as unknown as LocalWindow
    local.subscriptions = []
    local.notified = []
    document.hasFocus = () => false
    local.acpcLocal.notify = (...call: Call) => {
      local.notified.push(call)
      return Promise.resolve(true)
    }
    local.acpcLocal.subscribeSession = (
      id: string,
      after: number,
      onEvent: Subscription['onEvent'],
      onEnd: () => void,
    ) => {
      local.subscriptions.push({ id, after, onEvent, onEnd })
      return () => {}
    }
  })
  await sidebar(page).getByRole('link', { name: 'Repair the import' }).click()
  const subscriptions = () =>
    page.evaluate(
      (id) =>
        (window as unknown as LocalWindow).subscriptions
          .filter((subscription) => subscription.id === id)
          .map(({ after }) => after),
      SESSION_IDS.question,
    )
  await expect.poll(subscriptions).toHaveLength(1)
  const [head] = await subscriptions()
  const send = (kind: string, seq: number, decision?: string) =>
    page.evaluate(
      ({ id, event, decisionId }) => {
        const local = window as unknown as LocalWindow
        if (decisionId !== undefined)
          local.acpcLocal.attention = () =>
            Promise.resolve({
              status: 200,
              data: [{ type: 'permission', kind: 'local', id, decision_id: decisionId }],
            })
        local.subscriptions
          .filter((subscription) => subscription.id === id)
          .at(-1)
          ?.onEvent(event)
      },
      {
        id: SESSION_IDS.question,
        event: { logical_session_id: SESSION_IDS.question, kind, seq },
        decisionId: decision,
      },
    )
  await send('prompt_submitted', head + 1)
  await page.evaluate(
    (id) =>
      (window as unknown as LocalWindow).subscriptions
        .filter((subscription) => subscription.id === id)
        .at(-1)
        ?.onEnd(),
    SESSION_IDS.question,
  )
  await expect.poll(subscriptions).toEqual([head, head + 1])
  await send('permission_requested', head + 2, 'fresh-decision')
  await expect
    .poll(() => page.evaluate(() => (window as unknown as LocalWindow).notified))
    .toContainEqual(['acpc needs an approval', 'Open acpc to answer.'])
  await page.evaluate(() => {
    const local = window as unknown as LocalWindow
    local.acpcLocal.attention = () => Promise.resolve({ status: 200, data: [] })
  })
  await expect(sidebar(page).getByText('New answer')).toHaveCount(0)
  await send('prompt_finished', head + 3)
  await expect(sidebar(page).getByText('New answer')).toHaveCount(1)
})
