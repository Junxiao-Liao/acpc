import { expect } from '@playwright/test'
import { sendByEnter } from '../../support/actions'
import { savedTurn, watchCloudChat } from '../../support/cloudChat'
import { test } from '../../support/test'

const ID = '88888888-8888-4888-8888-888888888888'
const TITLE = 'Station notes'
const FIRST = savedTurn(ID, 1, {
  turn: 'turn-old',
  asked: 'Which list is older?',
  answered: 'The printed one.',
})
const ADDRESS = `/#/chat/${ID}`

test('a reply grows piece by piece, can be stopped and stays in the chat', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: TITLE, events: FIRST })
  await page.goto(ADDRESS)
  const message = page.getByLabel('Message')
  await expect(page.getByText('The printed one.')).toBeVisible()
  await message.fill('Compare both lists.')
  await sendByEnter(message)
  await expect(page.getByText('Compare both lists.')).toHaveCount(1)
  await expect(message).toHaveValue('')
  await expect(page.getByText('Starting', { exact: true })).toBeVisible()
  await chat.messagesArrived(1)

  const reply = { status: 'generating', request_id: chat.sent[0].request_id, turn_id: 'turn-1' }
  await chat.show({ ...reply, head: 3, start: 0, text: 'Two stations', prompt: chat.sent[0].text })
  await chat.show({ ...reply, head: 3, start: 12, text: ' differ' })
  await expect(page.getByText('Two stations differ')).toBeVisible()
  const whole = { ...reply, head: 3, start: 0, text: 'Two stations differ in their codes.' }
  await chat.restartFrom({ ...whole, prompt: chat.sent[0].text })
  await chat.show({ ...reply, head: 3, start: 900, text: 'a piece after a missing one' })
  await expect(page.getByText(whole.text)).toBeVisible()

  await message.fill('And the third list?')
  await message.press('Enter')
  await expect(message).toHaveValue('And the third list?')
  await page.getByRole('button', { name: 'Stop' }).click()
  await expect(page.getByText('Stopping')).toBeVisible()
  await expect.poll(() => chat.cancelled).toEqual(['turn-1'])
  chat.events = [
    ...FIRST,
    ...savedTurn(
      ID,
      4,
      { turn: 'turn-1', asked: chat.sent[0].text, answered: whole.text },
      { kind: 'prompt_cancelled' },
    ),
  ]
  await chat.show({ ...reply, status: 'cancelled', head: 6 })
  await expect(page.getByText('Stopped', { exact: true })).toBeVisible()
  await expect(page.getByText(whole.text)).toHaveCount(1)
  await expect(page.getByText('Compare both lists.')).toHaveCount(1)
  await sendByEnter(message)
  await expect
    .poll(() => chat.sent.map(({ text }) => text))
    .toEqual(['Compare both lists.', 'And the third list?'])
  expect(chat.sent[1].after_seq).toBe(6)
})

test('a message that failed is shown with its reason and sent again, never an older one', async ({
  page,
}) => {
  const chat = await watchCloudChat(page, { id: ID, title: TITLE, events: FIRST })
  await chat.openWith({
    status: 'failed',
    request_id: 'lost-request',
    turn_id: 'turn-lost',
    head: 3,
    error: 'the server restarted before this reply was finished',
    prompt: 'What about the stops?',
  })
  await page.goto(ADDRESS)
  await expect(page.getByText('What about the stops?')).toBeVisible()
  await expect(page.getByText('the server restarted before this reply was finished')).toBeVisible()
  await page.getByRole('button', { name: 'Try again' }).click()
  await expect(page.getByText('the server restarted')).toHaveCount(0)
  await expect(page.getByText('What about the stops?')).toHaveCount(1)
  await chat.messagesArrived(1)
  expect(chat.sent.map(({ text }) => text)).toEqual(['What about the stops?'])

  chat.events = [
    ...FIRST,
    ...savedTurn(
      ID,
      4,
      { turn: 'turn-1', asked: 'What about the stops?', answered: 'Half of them' },
      { kind: 'prompt_failed', reason: 'the harness ended with an error' },
    ),
  ]
  await chat.show({ status: 'failed', turn_id: 'turn-1', head: 6 })
  await expect(page.getByText('the harness ended with an error')).toHaveCount(1)
  await expect(page.getByText('Half of them')).toHaveCount(1)
  await page.getByRole('button', { name: 'Try again' }).click()
  await chat.messagesArrived(2)
  expect(chat.sent[1].text).toBe('What about the stops?')
  expect(chat.sent[1].request_id).not.toBe(chat.sent[0].request_id)
})

test('a page opened during a reply shows the question and the text so far', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: TITLE, events: FIRST })
  const reply = { status: 'generating', request_id: 'request-2', turn_id: 'turn-2', head: 3 }
  await chat.openWith({ ...reply, start: 0, text: 'So far', prompt: 'Which one is right?' })
  await page.goto(ADDRESS)
  await expect(page.getByText('Which one is right?')).toBeVisible()
  await expect(page.getByText('So far')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Stop' })).toBeVisible()
})

test('a message follows its reply however long the network was away', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: TITLE, events: FIRST })
  chat.acceptPrompt = (_, route) => route.abort()
  let lost = 0
  const answerAttempt = chat.answerAttempt
  chat.answerAttempt = (route) => {
    lost += 1
    return route.abort()
  }
  await page.goto(ADDRESS)
  await expect(page.getByText('The printed one.')).toBeVisible()
  const message = page.getByLabel('Message')
  await message.fill('Is anybody there?')
  await sendByEnter(message)
  await expect.poll(() => lost).toBeGreaterThanOrEqual(2)
  await expect(page.getByText(/Could not/)).toHaveCount(0)
  chat.events = [
    ...FIRST,
    ...savedTurn(ID, 4, { turn: 'turn-1', asked: 'Is anybody there?', answered: 'Yes.' }),
  ]
  chat.attempt = {
    status: 'saved',
    request_id: chat.sent[0].request_id,
    turn_id: 'turn-1',
    head: 6,
  }
  chat.answerAttempt = answerAttempt
  await expect(page.getByText('Yes.')).toBeVisible()
  await expect(page.getByText(/Could not/)).toHaveCount(0)
  await expect(page.getByText('Is anybody there?')).toHaveCount(1)
  await expect(message).toHaveValue('')
  expect(chat.sent).toHaveLength(1)
})

test('a refused message stays in the field and the page says why', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: TITLE, events: FIRST })
  chat.acceptPrompt = (_, route) =>
    route.fulfill({ status: 409, contentType: 'text/plain', body: 'a reply is running already' })
  await page.goto(ADDRESS)
  await expect(page.getByText('The printed one.')).toBeVisible()
  await page.getByLabel('Message').fill('One more thing')
  await sendByEnter(page.getByLabel('Message'))
  await expect(page.getByText('Could not send: a reply is running already')).toBeVisible()
  await expect(page.getByLabel('Message')).toHaveValue('One more thing')
})

test('a new chat opens its own page as soon as the message has arrived', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: TITLE })
  chat.listed = false
  await page.goto('/')
  await page.getByLabel('Message').fill('Write the launch note.')
  await sendByEnter(page.getByLabel('Message'))
  await expect(page).toHaveURL(new RegExp(`#/chat/${ID}$`))
  await expect(page.getByText('Write the launch note.')).toHaveCount(1)
  await chat.messagesArrived(1)
  const reply = { status: 'generating', request_id: chat.sent[0].request_id, turn_id: 'turn-1' }
  await chat.show({ ...reply, head: 0, start: 0, text: 'Dear readers' })
  await expect(page.getByText('Dear readers')).toBeVisible()
  await expect(page.getByRole('heading', { level: 1 })).toContainText(TITLE)
})
