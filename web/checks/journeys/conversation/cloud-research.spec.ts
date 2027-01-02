import { expect } from '@playwright/test'
import { sendByEnter } from '../../support/actions'
import { savedTurn, watchCloudChat } from '../../support/cloudChat'
import { test } from '../../support/test'

const ID = '89898989-8989-4989-8989-898989898989'
const TOPIC = 'Which stations changed their codes?'

const update = (part: string, fields: Record<string, unknown>) => ({
  kind: 'orchestration_update',
  session_id: ID,
  update: { sessionUpdate: 'research_update', turn_id: 'turn-1', part, ...fields },
})

test('a chat on the server researches and shows each finding as it arrives', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: 'Station codes' })
  await page.goto(`/#/chat/${ID}`)
  const message = page.getByLabel('Message')
  await message.pressSequentially('/deep-research ')
  await message.fill(TOPIC)
  await sendByEnter(message)
  await expect
    .poll(() => chat.sent.map(({ research }) => research))
    .toEqual([{ depth: 'standard' }])

  const running = {
    status: 'generating',
    request_id: chat.sent[0].request_id,
    turn_id: 'turn-1',
    head: 0,
  }
  const plan = update('plan', { questions: [{ text: 'Which codes are new?', state: 'open' }] })
  await chat.show({
    ...running,
    prompt: TOPIC,
    research: { depth: 'standard' },
    events_start: 0,
    events: [update('step', { step: 'research' }), plan],
  })
  const card = page.getByRole('region', { name: `Deep research: ${TOPIC}` })
  await expect(card.getByText('Which codes are new?')).toBeVisible()
  await expect(page.getByText(TOPIC, { exact: true })).toHaveCount(1)
  await chat.show({
    ...running,
    events_start: 2,
    events: [update('activity', { id: 'a1', kind: 'search', text: 'new station codes' })],
  })
  await expect(card.getByRole('heading', { name: /new station codes/ })).toBeVisible()
  await expect(card.getByText('Which codes are new?')).toBeVisible()

  chat.events = savedTurn(ID, 1, { turn: 'turn-1', asked: TOPIC, answered: 'Two of them.' })
  await chat.show({ ...running, status: 'saved', head: 3 })
  await expect(page.getByText('Two of them.')).toBeVisible()
  await expect(card).toHaveCount(0)
})

test('the first message of a new chat can be a research', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: TOPIC })
  await page.goto('/')
  await page.getByRole('button', { name: 'Add', exact: true }).click()
  await page.getByRole('menuitem', { name: 'Deep research' }).click()
  await page.getByLabel('Message').fill(TOPIC)
  await sendByEnter(page.getByLabel('Message'))
  await expect
    .poll(() => chat.sent.map(({ research }) => research))
    .toEqual([{ depth: 'standard' }])
})
