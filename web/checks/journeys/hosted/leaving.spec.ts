import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { SESSIONS } from '../../gallery/samples/desktop'
import { sendByEnter } from '../../support/actions'
import { mockApi, sessionEvent } from '../../support/api'
import { test } from '../../support/test'

const TEXT = 'Write the launch note'
const NEW_ID = '99999999-9999-4999-8999-999999999999'
const CHAT_ID = '11111111-1111-4111-8111-111111111111'

type Call = unknown[]
type LocalWindow = {
  acpcLocal: Record<string, unknown>
  finishStart: () => void
  prompts: Call[]
}

const message = (page: Page) => page.getByLabel('Message', { exact: true })
const sidebar = (page: Page) => page.getByRole('navigation', { name: 'Conversations' })
const heading = (page: Page, name: string) => page.getByRole('heading', { level: 1, name })

async function startSlowly(page: Page, promptReply: unknown) {
  await openDesktopPage(page)
  await page.evaluate(
    ({ id, sessions, reply }) => {
      const local = window as unknown as LocalWindow
      const created = { ...sessions[0], id, title: undefined, active: true, working: true }
      local.prompts = []
      local.acpcLocal.create = () =>
        new Promise((resolve) => {
          local.finishStart = () => {
            local.acpcLocal.sessions = () =>
              Promise.resolve({ status: 200, data: [created, ...sessions] })
            resolve({ status: 201, data: { id } })
          }
        })
      local.acpcLocal.prompt = (...call: Call) => {
        local.prompts.push(call)
        return Promise.resolve(reply)
      }
    },
    { id: NEW_ID, sessions: SESSIONS, reply: promptReply },
  )
  await message(page).fill(TEXT)
  await sendByEnter(message(page))
}

async function finishStart(page: Page) {
  await page.waitForFunction(() => (window as unknown as LocalWindow).finishStart !== undefined)
  await page.evaluate(() => (window as unknown as LocalWindow).finishStart())
}

const sentPrompts = (page: Page) =>
  page.evaluate(() => (window as unknown as LocalWindow).prompts.map(([id, text]) => [id, text]))

test('the first message is sent although another session was opened meanwhile', async ({
  page,
}) => {
  await startSlowly(page, { status: 202, data: { turn_id: 'one' } })
  await sidebar(page).getByRole('link', { name: 'Weekly report' }).click()
  await expect(heading(page, 'Weekly report')).toBeVisible()
  await finishStart(page)
  await expect(sidebar(page).getByRole('link', { name: TEXT })).toBeVisible()
  await expect.poll(() => sentPrompts(page)).toEqual([[NEW_ID, TEXT]])
  await expect(heading(page, 'Weekly report')).toBeVisible()
  await page.getByRole('link', { name: 'New session' }).click()
  await expect(message(page)).toHaveValue('')
})

test('a first message that failed meanwhile is named and waits in its session', async ({
  page,
}) => {
  await startSlowly(page, { status: 409, data: null, error: 'The harness is busy' })
  await sidebar(page).getByRole('link', { name: 'Weekly report' }).click()
  await expect(heading(page, 'Weekly report')).toBeVisible()
  await finishStart(page)
  await expect(page.getByText(`“${TEXT}”: The harness is busy`)).toBeVisible()
  await sidebar(page).getByRole('link', { name: TEXT }).click()
  await expect(message(page)).toHaveValue(TEXT)
})

test('coming back to a start shows it still running and then its session', async ({ page }) => {
  await startSlowly(page, { status: 202, data: { turn_id: 'one' } })
  await sidebar(page).getByRole('link', { name: 'Weekly report' }).click()
  await page.getByRole('link', { name: 'New session' }).click()
  await expect(page.getByRole('main').getByText(TEXT)).toBeVisible()
  await expect(message(page)).toHaveValue('')
  await finishStart(page)
  await expect(heading(page, TEXT)).toBeVisible()
  await expect.poll(() => sentPrompts(page)).toEqual([[NEW_ID, TEXT]])
})

async function startChatSlowly(page: Page, promptReply: { status: number; json: unknown }) {
  const chat = { id: CHAT_ID, title: TEXT, created_at_ms: 1 }
  const prompts: string[] = []
  let finishCreation = () => {}
  const creation = new Promise<void>((resolve) => {
    finishCreation = resolve
  })
  let created = false
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/cloud/chats' && request.method() === 'POST')
      return creation.then(() => {
        created = true
        return route.fulfill({ status: 201, json: chat })
      })
    if (url.pathname === '/api/cloud/chats') return route.fulfill({ json: created ? [chat] : [] })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/prompts`) {
      prompts.push(request.postDataJSON().text)
      return route.fulfill(promptReply)
    }
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/events`) return route.fulfill({ json: [] })
    return undefined
  })
  await page.goto('/')
  await message(page).fill(TEXT)
  await sendByEnter(message(page))
  await page.getByRole('link', { name: 'Projects' }).click()
  await expect(heading(page, 'Projects')).toBeVisible()
  finishCreation()
  return prompts
}

test('the first message of a chat is sent although another page was opened meanwhile', async ({
  page,
}) => {
  const prompts = await startChatSlowly(page, {
    status: 200,
    json: [
      sessionEvent(CHAT_ID, 1, { kind: 'prompt_submitted', text: TEXT, turn_id: 'turn-1' }),
      sessionEvent(CHAT_ID, 2, { kind: 'prompt_finished', turn_id: 'turn-1' }),
    ],
  })
  await expect(sidebar(page).getByRole('link', { name: TEXT })).toBeVisible()
  await expect.poll(() => prompts).toEqual([TEXT])
  await expect(heading(page, 'Projects')).toBeVisible()
})

test('a first message of a chat that failed meanwhile is named and waits in its chat', async ({
  page,
}) => {
  await startChatSlowly(page, { status: 413, json: { error: 'too large' } })
  await expect(page.getByText(`“${TEXT}”: `)).toBeVisible()
  await expect(heading(page, 'Projects')).toBeVisible()
  await page.goto(`/#/chat/${CHAT_ID}`)
  await expect(message(page)).toHaveValue(TEXT)
})
