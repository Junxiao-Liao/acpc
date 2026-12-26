import { expect, test } from '@playwright/test'

import { openDesktopPage } from '../gallery/desktopPage'
import { runningConversation } from '../gallery/samples/conversations'
import { SESSION_IDS } from '../gallery/samples/desktop'
import { agentUpdate, eventLog } from '../gallery/samples/eventLog'
import { mockApi } from '../support/api'
import { watchLocalHost } from '../support/localHost'

const CHAT_ID = '99999999-9999-4999-8999-999999999999'

test('a saved chat changes its model after a confirmation and keeps the old one on failure', async ({
  page,
}) => {
  const targets = [
    { harness: 'alpha', models: ['alpha-fast', 'alpha-deep'], default_model: 'alpha-fast' },
    { harness: 'beta', models: ['beta-deep'], default_model: 'beta-deep' },
  ]
  const switches: unknown[] = []
  let effective = { harness: 'beta', model: 'beta-deep', source: 'project' }
  await mockApi(page, (url, route, request) => {
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({
        json: [{ id: CHAT_ID, title: 'Targeted chat', project_id: null, created_at_ms: 1 }],
      })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/targets`)
      return route.fulfill({ json: { targets, ...effective } })
    if (url.pathname === `/api/cloud/chats/${CHAT_ID}/events`) return route.fulfill({ json: [] })
    if (url.pathname !== `/api/cloud/chats/${CHAT_ID}/switch`) return undefined
    switches.push(request.postDataJSON())
    if (switches.length === 1) return route.fulfill({ status: 409, body: 'target unavailable' })
    effective = { harness: 'alpha', model: 'alpha-deep', source: 'chat' }
    return route.fulfill({ json: [] })
  })

  await page.goto('/')
  await page.getByRole('link', { name: 'Targeted chat' }).click()
  const menu = page.getByRole('dialog', { name: 'Choose model and effort' })
  const chooseAlphaDeep = async () => {
    await page.getByLabel('Search models').fill('alph deep')
    await menu.getByRole('option', { name: 'Alpha Deep' }).click()
    await expect(menu).toContainText('Switch to Alpha Deep?')
    await menu.getByRole('button', { name: 'Switch' }).click()
  }
  const current = page.getByRole('button', { name: 'Model: Beta Deep' })
  await current.click()
  await expect(menu.getByRole('option')).toHaveCount(3)
  await chooseAlphaDeep()
  await expect.poll(() => switches.length).toBe(1)
  await expect(page.getByText(/not available|Could not|still/)).toBeVisible()
  await expect(current).toBeVisible()

  await chooseAlphaDeep()
  await expect(page.getByRole('button', { name: 'Model: Alpha Deep' })).toBeVisible()
  await expect(page.getByText(/not available|Could not|still/)).toHaveCount(0)
  expect(switches).toEqual([
    { harness: 'alpha', model: 'alpha-deep' },
    { harness: 'alpha', model: 'alpha-deep' },
  ])
})

test('a model chosen while the agent works is shown as the next one until it is used', async ({
  page,
}) => {
  const id = SESSION_IDS.running
  await openDesktopPage(page, {}, '#/sessions')
  const host = await watchLocalHost(page)
  await page.evaluate((hash) => {
    location.hash = hash
  }, `#/session/${id}`)
  await host.replyWith('setModel', { model_id: 'gpt-5.5-mini' })
  const model = page.getByRole('button', { name: /^Model:/ })
  await expect(model).toHaveText(/^Model: GPT-5.5 High/)
  await model.click()
  await page
    .getByRole('dialog', { name: 'Choose model and effort' })
    .getByRole('option', { name: /mini/i })
    .click()
  const known = runningConversation(id).length
  const sent = (after: number, updates: Record<string, unknown>[]) =>
    eventLog(id, updates.map(agentUpdate)).map((event) => ({
      ...event,
      seq: event.seq + known + after,
    }))
  const nextTurn = (modelId: string | null, thoughtLevel: string | null) => ({
    sessionUpdate: 'next_turn_update',
    harnessId: null,
    modelId,
    thoughtLevel,
  })
  await host.send(sent(0, [nextTurn('gpt-5.5-mini', null)]))
  await expect(model).toHaveText(/^Model: GPT-5.5 High.* → GPT-5.5 mini$/)
  await host.send(sent(1, [nextTurn('gpt-5.5-mini', 'low')]))
  await expect(model).toHaveText(/ → GPT-5.5 mini Low$/)
  const used = { sessionUpdate: 'current_model_update', currentModelId: 'gpt-5.5-mini' }
  await host.send(sent(2, [used, nextTurn(null, null)]))
  await expect(model).toHaveText(/^Model: GPT-5.5 mini/)
  await expect(model).not.toContainText('→')
  expect(await host.callsOf('setModel')).toEqual([[id, 'gpt-5.5-mini']])
})
