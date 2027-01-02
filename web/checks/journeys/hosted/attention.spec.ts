import { expect, type Page } from '@playwright/test'
import { eventsAfter, mockApi, sessionEvent } from '../../support/api'
import { test } from '../../support/test'

const TEMPORARY_ID = '22222222-2222-4222-8222-222222222222'
const CHAT_ID = '22222222-2222-4222-8222-222222222224'
const DECISION_ID = '33333333-3333-4333-8333-333333333333'

const REQUESTED = sessionEvent(TEMPORARY_ID, 1, {
  kind: 'permission_requested',
  card: {
    decision_id: DECISION_ID,
    title: 'Review the exact request',
    can_approve: true,
    can_deny: true,
    can_always_this_session: false,
  },
})
const TEMPORARY_ITEM = {
  kind: 'secret',
  id: TEMPORARY_ID,
  decision_id: DECISION_ID,
  type: 'permission',
}

const waitingList = (page: Page) =>
  page
    .getByRole('navigation', { name: 'Conversations' })
    .getByRole('region', { name: 'Waiting for you' })

test('a request of another conversation is found in the sidebar and answered there', async ({
  page,
}) => {
  const decisions: unknown[] = []
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/attention') return route.fulfill({ json: [TEMPORARY_ITEM] })
    if (url.pathname === `/api/secret-chats/${TEMPORARY_ID}/events`)
      return route.fulfill({ json: eventsAfter(url, [REQUESTED]) })
    if (
      request.method() === 'POST' &&
      url.pathname === `/api/secret-chats/${TEMPORARY_ID}/permissions/${DECISION_ID}`
    ) {
      decisions.push(request.postDataJSON())
      return route.fulfill({ json: { status: 'resolved' } })
    }
    return undefined
  })

  await page.goto('/')
  await waitingList(page).getByRole('link', { name: 'Temporary chat' }).click()
  const dock = page.getByRole('region', { name: 'Waiting for your answer' })
  await expect(dock.getByRole('heading', { name: 'Review the exact request' })).toBeVisible()
  await dock.getByRole('button', { name: 'Deny' }).click()
  await expect.poll(() => decisions).toEqual([{ decision: 'deny' }])
  await expect(dock.getByRole('button', { name: 'Deny' })).toBeDisabled()
})

test('several waiting conversations are listed by name and open the chosen one', async ({
  page,
}) => {
  await mockApi(page, (url, route, request) => {
    if (request.method() === 'GET' && url.pathname === '/api/cloud/chats')
      return route.fulfill({
        json: [{ id: CHAT_ID, title: 'Reachable saved title', project_id: null, created_at_ms: 1 }],
      })
    if (url.pathname === '/api/attention')
      return route.fulfill({
        json: [
          {
            kind: 'cloud',
            id: CHAT_ID,
            decision_id: 'cccccccc-cccc-4ccc-8ccc-cccccccccccc',
            type: 'permission',
          },
          TEMPORARY_ITEM,
        ],
      })
    if (url.pathname === `/api/secret-chats/${TEMPORARY_ID}/events`)
      return route.fulfill({ json: eventsAfter(url, [REQUESTED]) })
    return undefined
  })

  await page.goto('/')
  const waiting = waitingList(page)
  await expect(waiting.getByRole('link')).toHaveCount(2)
  await expect(waiting.getByRole('link', { name: 'Reachable saved title' })).toBeVisible()
  await waiting.getByRole('link', { name: 'Temporary chat' }).click()
  const dock = page.getByRole('region', { name: 'Waiting for your answer' })
  await expect(dock.getByRole('heading', { name: 'Review the exact request' })).toBeVisible()
})
