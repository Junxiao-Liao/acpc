import { expect, type Page } from '@playwright/test'
import { chooseFromTitleMenu } from '../../support/actions'
import { answer, eventsAfter, mockApi, sessionEvent } from '../../support/api'
import { test } from '../../support/test'

const FIRST = '22222222-2222-4222-8222-222222222222'
const SECOND = '33333333-3333-4333-8333-333333333333'

type Running = { id: string; title: string | null }

async function mockRunningChats(page: Page, running: Running[]) {
  let started = 0
  await mockApi(page, (url, route, request) => {
    const [, id, part] = /^\/api\/secret-chats\/([^/]+)(?:\/(\w+))?$/.exec(url.pathname) ?? []
    if (url.pathname === '/api/secret-chats') {
      if (request.method() === 'GET') return route.fulfill({ json: running })
      started += 1
      running.push({ id: SECOND, title: null })
      return route.fulfill({ status: 201, json: { id: SECOND } })
    }
    if (request.method() === 'DELETE') {
      running.splice(
        running.findIndex((chat) => chat.id === id),
        1,
      )
      return route.fulfill({ status: 204 })
    }
    if (part === 'events') {
      const events = id === FIRST ? [sessionEvent(FIRST, 1, answer('Two trains an hour.'))] : []
      return route.fulfill({ json: eventsAfter(url, events) })
    }
    return undefined
  })
  return { started: () => started }
}

test('a running temporary chat is in the sidebar of every page and can be ended there', async ({
  page,
}) => {
  await mockRunningChats(page, [{ id: FIRST, title: 'How often does it run?' }])
  await page.goto('/')
  const row = page.getByRole('link', { name: 'How often does it run?' })
  await row.click()
  await expect(page.getByText('Two trains an hour.')).toBeVisible()
  await expect(page.getByText('Not saved', { exact: true })).toBeVisible()
  await chooseFromTitleMenu(page, 'End temporary chat')
  await page.getByRole('dialog').getByRole('button', { name: 'End temporary chat' }).click()
  await expect(page.getByRole('heading', { name: 'What should we work on?' })).toBeVisible()
  await expect(row).toHaveCount(0)
})

test('Temporary starts another chat once the last one was used', async ({ page }) => {
  const chats = await mockRunningChats(page, [{ id: FIRST, title: 'How often does it run?' }])
  await page.goto('/')
  const temporary = page.getByRole('button', { name: 'Temporary', exact: true })
  await temporary.click()
  await expect(page).toHaveURL(new RegExp(SECOND))
  await expect(page.getByRole('link', { name: 'How often does it run?' })).toBeVisible()
  await page.getByRole('link', { name: 'New chat', exact: true }).click()
  await temporary.click()
  await expect(page).toHaveURL(new RegExp(SECOND))
  expect(chats.started()).toBe(1)
})

test('the reason why a temporary chat could not start is shown', async ({ page }) => {
  await mockApi(page, (url, route, request) => {
    if (url.pathname !== '/api/secret-chats' || request.method() !== 'POST') return undefined
    return route.fulfill({
      status: 409,
      contentType: 'text/plain; charset=utf-8',
      body: 'temporary chat limit reached',
    })
  })
  await page.goto('/')
  await page.getByRole('button', { name: 'Temporary', exact: true }).click()
  await expect(
    page.getByText('Could not start a temporary chat: temporary chat limit reached'),
  ).toBeVisible()
})

test('a chat on the server offers skills and no commands that steer a harness', async ({
  page,
}) => {
  await mockApi(page, (url, route) => {
    if (url.pathname === '/api/secret-chats')
      return route.fulfill({ json: [{ id: FIRST, title: 'Trains' }] })
    if (url.pathname === `/api/secret-chats/${FIRST}/controls`)
      return route.fulfill({
        json: {
          models: [{ id: 'small', name: 'Small' }],
          current_model: 'small',
          config_options: [],
          commands: [
            { name: 'goal', description: 'Work until a goal is reached' },
            { name: 'compact', description: 'Shorten the conversation' },
            { name: 'timetables', description: 'Read a timetable' },
          ],
        },
      })
    if (url.pathname.endsWith('/events')) return route.fulfill({ json: [] })
    return undefined
  })
  await page.goto(`/#/temporary/${FIRST}`)
  const composer = page.getByLabel('Message')
  await expect(composer).toBeEnabled()
  await composer.pressSequentially('/')
  const commands = page.getByRole('listbox')
  await expect(commands.getByRole('option', { name: /\/timetables/ })).toBeVisible()
  for (const hidden of [/\/tiers/, /\/goal/, /\/compact/])
    await expect(commands.getByRole('option', { name: hidden })).toHaveCount(0)
})
