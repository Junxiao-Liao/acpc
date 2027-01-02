import { expect, type Request, type Route } from '@playwright/test'
import { sendByEnter } from '../../support/actions'
import { answer, eventsAfter, mockApi, sessionEvent } from '../../support/api'
import { expectNoSidewaysScroll } from '../../support/pageChecks'
import { test } from '../../support/test'

const CHAT_ID = '11111111-1111-4111-8111-111111111111'
const TEXT = 'Write the launch note.'
const UNCERTAIN = /did not answer|not known|not certain|Could not/

test('a new chat keeps its text and is created once, however often sending is repeated', async ({
  page,
}) => {
  const created = new Set<string>()
  const prompts: Array<Record<string, unknown>> = []
  const batch = [
    sessionEvent(CHAT_ID, 1, { kind: 'prompt_submitted', text: TEXT, turn_id: 'turn-1' }),
    sessionEvent(CHAT_ID, 2, { ...answer('Launch note saved.'), turn_id: 'turn-1' }),
    sessionEvent(CHAT_ID, 3, { kind: 'prompt_finished', turn_id: 'turn-1' }),
  ]
  const create = (route: Route, request: Request) => {
    const body = request.postDataJSON()
    expect(body.title).toBe(TEXT)
    expect(body.id).toMatch(/^[0-9a-f-]{36}$/)
    const answerLost = created.size === 0
    created.add(body.id)
    return answerLost
      ? route.fulfill({ status: 500, body: 'created but response lost' })
      : route.fulfill({ status: 201, json: { id: CHAT_ID } })
  }
  const send = (route: Route, request: Request) => {
    prompts.push(request.postDataJSON())
    return prompts.length === 1
      ? route.fulfill({ status: 500, body: 'fixture failure' })
      : route.fulfill({
          status: 202,
          json: {
            status: 'saved',
            request_id: prompts[1].request_id,
            turn_id: 'turn-1',
            head: 3,
          },
        })
  }
  await mockApi(page, (url, route, request) => {
    if (request.method() === 'POST' && url.pathname === '/api/cloud/chats')
      return create(route, request)
    if (request.method() === 'POST' && url.pathname === `/api/cloud/chats/${CHAT_ID}/prompts`)
      return send(route, request)
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/events`)
      return route.fulfill({ json: eventsAfter(url, batch) })
    return undefined
  })

  await page.goto('/')
  const message = page.getByLabel('Message')
  const sendButton = page.getByRole('button', { name: 'Send', exact: true })
  await message.fill(TEXT)
  for (const attempt of [1, 2]) {
    await sendButton.click()
    await expect.poll(() => created.size + prompts.length).toBe(attempt)
    await expect(page.getByText(UNCERTAIN)).toBeVisible()
    await expect(message).toHaveValue(TEXT)
  }
  await sendButton.click()
  await expect(page.getByText('Launch note saved.')).toBeVisible()
  expect(created.size).toBe(1)
  expect(prompts).toHaveLength(2)
  expect(prompts[0].request_id).toBe(prompts[1].request_id)
  await expect(message).toHaveValue('')
})

test('a phone composer takes several lines, sends with Enter and stays in view', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await mockApi(page, () => undefined)
  await page.goto('/')
  const message = page.getByLabel('Message')
  const send = page.getByRole('button', { name: 'Send', exact: true })
  await message.click()
  await message.fill('first line')
  await message.press('Shift+Enter')
  await message.pressSequentially('second line')
  await expect(message).toHaveValue('first line\nsecond line')
  await expect(page.getByText('What should we work on?')).toBeInViewport({ ratio: 1 })
  await expectNoSidewaysScroll(page)
  await sendByEnter(message)
  await expect(page.getByText(UNCERTAIN)).toBeVisible()
  await expect(message).toHaveValue('first line\nsecond line')

  for (const size of [
    { width: 320, height: 640 },
    { width: 390, height: 500 },
  ]) {
    await page.setViewportSize(size)
    await expect(message).toBeInViewport({ ratio: 1 })
    await expect(send).toBeInViewport({ ratio: 1 })
    await expectNoSidewaysScroll(page)
  }
})
