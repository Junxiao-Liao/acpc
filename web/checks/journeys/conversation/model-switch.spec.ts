import { expect, type Page } from '@playwright/test'
import { openDesktopPage } from '../../gallery/desktopPage'
import { runningConversation } from '../../gallery/samples/conversations'
import { SESSION_IDS } from '../../gallery/samples/desktop'
import { agentUpdate, eventLog } from '../../gallery/samples/eventLog'
import { savedTurn, watchCloudChat } from '../../support/cloudChat'
import { watchLocalHost } from '../../support/localHost'
import { test } from '../../support/test'

const ID = '99999999-9999-4999-8999-999999999999'
const TITLE = 'Targeted chat'
const TARGETS = [
  { harness: 'alpha', models: ['alpha-fast', 'alpha-deep'], default_model: 'alpha-fast' },
  { harness: 'beta', models: ['beta-deep'], default_model: 'beta-deep' },
]
const EFFORTS = [
  { value: 'low', name: 'Low' },
  { value: 'high', name: 'High' },
]

async function offerModels(page: Page) {
  const offer = {
    targets: TARGETS,
    current: { harness: 'beta', model: 'beta-deep', source: 'project' },
    efforts: [] as typeof EFFORTS,
    switches: [] as Array<{ harness: string; model: string }>,
    refusal: null as string | null,
  }
  await page.route(`**/api/cloud/chats/${ID}/targets`, (route) =>
    route.fulfill({
      json: { targets: offer.targets, ...offer.current, effort_options: offer.efforts },
    }),
  )
  await page.route(`**/api/cloud/chats/${ID}/switch`, (route) => {
    const chosen = route.request().postDataJSON()
    offer.switches.push(chosen)
    if (offer.refusal !== null)
      return route.fulfill({
        status: 409,
        contentType: 'text/plain; charset=utf-8',
        body: offer.refusal,
      })
    offer.current = { ...chosen, source: 'chat' }
    return route.fulfill({ json: [] })
  })
  return offer
}

test('one click changes the model of a saved chat and a refused one says why', async ({ page }) => {
  await watchCloudChat(page, { id: ID, title: TITLE })
  const offer = await offerModels(page)
  offer.refusal = 'this server does not offer this model'
  await page.goto(`/#/chat/${ID}`)
  const menu = page.getByRole('dialog', { name: 'Choose model and effort' })
  const chooseAlphaDeep = async () => {
    await page.getByLabel('Search models').fill('alph deep')
    await menu.getByRole('option', { name: 'Alpha Deep' }).click()
  }
  const current = page.getByRole('button', { name: 'Model: Beta Deep' })
  await current.click()
  await expect(menu.getByRole('option')).toHaveCount(3)
  await chooseAlphaDeep()
  const refused = page.getByText(
    'Could not change the model: this server does not offer this model',
  )
  await expect(refused).toBeVisible()
  await expect(current).toBeVisible()

  offer.refusal = null
  await chooseAlphaDeep()
  await expect(page.getByRole('button', { name: 'Model: Alpha Deep' })).toBeVisible()
  await expect(menu).toHaveCount(0)
  await expect(refused).toHaveCount(0)
  const chosen = { harness: 'alpha', model: 'alpha-deep' }
  await expect.poll(() => offer.switches).toEqual([chosen, chosen])
})

test('the model changes while a reply is written and its efforts follow', async ({ page }) => {
  const reply = { status: 'generating', request_id: 'request-1', turn_id: 'turn-1', head: 3 }
  const events = savedTurn(ID, 1, { turn: 'turn-0', asked: 'Which one?', answered: 'This one.' })
  const chat = await watchCloudChat(page, { id: ID, title: TITLE, events })
  await chat.openWith({ ...reply, prompt: 'And why?', start: 0, text: 'Because it' })
  const offer = await offerModels(page)
  await page.goto(`/#/chat/${ID}`)
  await expect(page.getByText('Because it')).toBeVisible()
  await page.getByRole('button', { name: 'Model: Beta Deep' }).click()
  const menu = page.getByRole('dialog', { name: 'Choose model and effort' })
  await menu.getByRole('option', { name: 'Alpha Fast' }).click()
  const changed = page.getByRole('button', { name: 'Model: Alpha Fast' })
  await expect(changed).toBeVisible()
  await expect(menu).toHaveCount(0)

  await changed.click()
  await expect(menu.getByRole('option')).toHaveCount(3)
  await expect(menu.getByText('Effort')).toHaveCount(0)
  offer.efforts = EFFORTS
  await chat.changeCatalog()
  await expect(menu.getByText('High')).toBeVisible()
  await chat.show({ ...reply, start: 10, text: ' is older.' })
  await expect(page.getByText('Because it is older.')).toBeVisible()
})

test('a very long list of models grows while it is scrolled', async ({ page }) => {
  const models = Array.from({ length: 1500 }, (_, index) => `model-${index}`)
  await watchCloudChat(page, { id: ID, title: TITLE })
  const offer = await offerModels(page)
  offer.targets = [{ harness: 'alpha', models, default_model: 'model-0' }]
  offer.current = { harness: 'alpha', model: 'model-700', source: 'chat' }

  await page.goto(`/#/chat/${ID}`)
  await page.getByRole('button', { name: 'Model: Model 700' }).click()
  const options = page.getByRole('dialog').getByRole('option')
  const chosen = options.filter({ hasText: /^Model 700$/ })
  await expect(chosen).toBeInViewport()
  expect(await options.count()).toBeLessThan(models.length)
  const last = options.filter({ hasText: /^Model 1499$/ })
  await expect(async () => {
    await options.last().scrollIntoViewIfNeeded()
    await expect(last).toBeInViewport({ timeout: 100 })
  }).toPass()
  await page.getByLabel('Search models').fill('1499')
  await expect(options).toHaveCount(1)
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
