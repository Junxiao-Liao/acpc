import { expect, test } from '@playwright/test'

import { openDetails } from '../support/actions'
import { answer, eventsAfter, mockApi, sessionEvent } from '../support/api'

const CHAT_ID = '88888888-8888-4888-8888-888888888888'

const chatNamed = (title: string) => [{ id: CHAT_ID, title, project_id: null, created_at_ms: 1 }]

const agentMessage = (seq: number, messageId: string, text: string) =>
  sessionEvent(CHAT_ID, seq, {
    kind: 'agent_update',
    update: { sessionUpdate: 'agent_message', messageId, content: [{ type: 'text', text }] },
  })

const historyPage = (floor: number, head: number, before: number | null) => ({
  version: 1,
  logical_session_id: CHAT_ID,
  head,
  floor,
  before,
  state: [] as unknown[],
  events: [] as unknown[],
})

test('a reply whose answer was lost is looked up and shown once, not sent again', async ({
  page,
}) => {
  const turn = { turn_id: 'turn-reconciled' }
  const batch = [
    sessionEvent(CHAT_ID, 1, {
      kind: 'prompt_submitted',
      text: 'Confirm reconciliation.',
      ...turn,
    }),
    sessionEvent(CHAT_ID, 2, { ...answer('Exactly one saved reply.'), ...turn }),
    sessionEvent(CHAT_ID, 3, { kind: 'prompt_finished', ...turn }),
  ]
  const sentIds: string[] = []
  const lookedUpIds: Array<string | null> = []
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({ json: chatNamed('Reconciliation chat') })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/events`)
      return route.fulfill({ json: sentIds.length === 0 ? [] : eventsAfter(url, batch) })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/prompts`) {
      sentIds.push(request.postDataJSON().request_id)
      return route.fulfill({ status: 500, body: 'lost response' })
    }
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/attempt`) {
      const requestId = url.searchParams.get('request_id')
      lookedUpIds.push(requestId)
      return route.fulfill({
        json:
          lookedUpIds.length === 1
            ? { status: 'generating', request_id: requestId, text: 'Partial unsaved' }
            : { status: 'saved', request_id: requestId, turn_id: 'turn-reconciled', head: 3 },
      })
    }
    return undefined
  })

  await page.goto('/')
  await page.getByRole('link', { name: 'Reconciliation chat' }).click()
  await page.getByLabel('Message').fill('Confirm reconciliation.')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(page.getByText('Exactly one saved reply.')).toBeVisible({ timeout: 8000 })
  await expect(page.getByText('Exactly one saved reply.')).toHaveCount(1)
  expect(sentIds).toHaveLength(1)
  expect(sentIds[0]).toMatch(/^[0-9a-f-]{36}$/)
  expect(new Set(lookedUpIds)).toEqual(new Set(sentIds))
})

test('a long saved chat opens at its latest answer, below the header of a phone', async ({
  page,
}) => {
  const events = Array.from({ length: 12 }, (_, index) => {
    const turn = { turn_id: `turn-${index + 1}` }
    const seq = index * 3 + 1
    return [
      sessionEvent(CHAT_ID, seq, {
        kind: 'prompt_submitted',
        text: `Question ${index + 1} with enough text to make the reading column grow`,
        ...turn,
      }),
      sessionEvent(CHAT_ID, seq + 1, {
        ...answer(`Answer ${index + 1} ${'latest sample '.repeat(8)}`),
        ...turn,
      }),
      sessionEvent(CHAT_ID, seq + 2, { kind: 'prompt_finished', ...turn }),
    ]
  }).flat()
  await mockApi(page, (url, route) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({ json: chatNamed('Twelve turn chat with a very long title') })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/history`)
      return route.fulfill({
        json: {
          ...historyPage(2, 36, null),
          state: [agentMessage(2, 'overlap', 'stale overlapping prefix')],
          events: events.filter(({ seq }) => seq >= 2),
        },
      })
    return undefined
  })

  for (const size of [
    { width: 390, height: 844 },
    { width: 320, height: 640 },
  ]) {
    await page.setViewportSize(size)
    await page.goto('/')
    const navigation = page.getByRole('button', { name: 'Open navigation' })
    await navigation.click()
    await page
      .getByRole('navigation', { name: 'Conversations' })
      .getByRole('link', { name: /Twelve turn chat/ })
      .click()
    const lastAnswer = page.getByText(/Answer 12/)
    await expect(lastAnswer).toBeInViewport({ ratio: 1 })
    const title = page.getByRole('heading', { level: 1 })
    const [menuBox, titleBox, answerBox, composerBox] = await Promise.all(
      [navigation, title, lastAnswer, page.getByLabel('Message')].map((part) => part.boundingBox()),
    )
    if (!menuBox || !titleBox || !answerBox || !composerBox) throw new Error('a part is not shown')
    expect(menuBox.x + menuBox.width).toBeLessThanOrEqual(titleBox.x)
    expect(titleBox.y + titleBox.height).toBeLessThanOrEqual(answerBox.y)
    expect(answerBox.y + answerBox.height).toBeLessThanOrEqual(composerBox.y)
    await expect(page.getByText('stale overlapping prefix')).toHaveCount(0)
  }
})

test('earlier messages load page by page and leave nothing of an old state behind', async ({
  page,
}) => {
  const requestedPages: Array<string | null> = []
  const oldState = [
    sessionEvent(CHAT_ID, 91, {
      kind: 'agent_update',
      update: { sessionUpdate: 'usage_update', used: 999999, size: 999999 },
    }),
    sessionEvent(CHAT_ID, 92, {
      kind: 'permission_requested',
      card: {
        decision_id: '99999999-9999-4999-8999-999999999999',
        title: 'Expired older approval',
        can_approve: true,
        can_deny: true,
      },
    }),
  ]
  const finished = (floor: number, head: number) =>
    Array.from({ length: head - floor + 1 }, (_, index) =>
      sessionEvent(CHAT_ID, floor + index, { kind: 'prompt_finished' }),
    )
  const olderPage = (before: number) => {
    const floor = before - 4
    return {
      ...historyPage(floor, before - 1, before),
      state: [
        ...(floor === 93 ? oldState : []),
        agentMessage(floor, `overlap-${floor}`, 'overlapping older prefix'),
      ],
      events: finished(floor, before - 1),
    }
  }
  await mockApi(page, (url, route) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({ json: chatNamed('Long saved chat') })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/history`) {
      const before = url.searchParams.get('before')
      requestedPages.push(before)
      return route.fulfill({
        json:
          before === null
            ? {
                ...historyPage(97, 100, null),
                events: [...finished(97, 99), agentMessage(100, 'newest', 'The newest message')],
              }
            : olderPage(Number(before)),
      })
    }
    return undefined
  })

  await page.goto('/')
  await page.getByRole('link', { name: 'Long saved chat' }).click()
  await expect.poll(() => requestedPages).toEqual([null])
  const earlier = page.getByRole('button', { name: 'Earlier messages' })
  const expected: Array<string | null> = [null]
  for (const before of ['97', '93', '89', '85', '81']) {
    expected.push(before)
    await earlier.click()
    await expect.poll(() => requestedPages).toEqual(expected)
  }
  await expect(earlier).toBeEnabled()
  await expect(page.getByText('The newest message')).toBeVisible()
  await expect(page.getByText('overlapping older prefix')).toHaveCount(0)
  await expect(page.getByText('Expired older approval')).toHaveCount(0)
  await expect(await openDetails(page)).not.toContainText('1M of 1M')
})

test('what cannot be read is left out in the open, and the rest is shown', async ({ page }) => {
  let answers = 0
  const events = [
    agentMessage(1, 'first', 'Before the broken part'),
    { logical_session_id: CHAT_ID, kind: 'agent_update' },
    'not an event',
    agentMessage(4, 'second', 'After the broken part'),
  ]
  const live = [
    'id: 5\nevent: session_event\ndata: {broken\n\n',
    `id: 6\nevent: session_event\ndata: ${JSON.stringify(agentMessage(6, 'third', 'And still going on'))}\n\n`,
  ]
  await mockApi(page, (url, route) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({ json: chatNamed('Broken chat') })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/stream`)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: `retry: 60000\n${live.join('')}`,
      })
    if (url.pathname !== `/api/cloud/chats/${CHAT_ID}/history`) return undefined
    answers += 1
    if (answers === 1)
      return route.fulfill({ contentType: 'application/json', body: '{"version":1' })
    return route.fulfill({ json: { ...historyPage(1, 4, null), events } })
  })

  await page.goto('/')
  await page.getByRole('link', { name: 'Broken chat' }).click()
  await expect(page.getByText('Reconnecting')).toBeVisible()
  await expect(page.getByText('And still going on')).toBeVisible()
  await expect(page.getByText('Reconnecting')).toHaveCount(0)
  await expect(page.getByText('Before the broken part')).toBeVisible()
  await expect(page.getByText('After the broken part')).toBeVisible()
  await expect(page.getByText('Part of this conversation could not be shown')).toHaveCount(2)
  await expect(page.getByRole('textbox', { name: 'Message' })).toBeEnabled()
})
