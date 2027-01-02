import { expect } from '@playwright/test'
import { chooseFromTitleMenu } from '../../support/actions'
import { savedTurn, watchCloudChat } from '../../support/cloudChat'
import { test } from '../../support/test'

const ID = '88888888-8888-4888-8888-888888888888'
const TITLE = 'Station notes'
const TURN = { turn: 'turn-old', asked: 'Which list is older?', answered: 'The printed one.' }

test('a deleted chat leaves at once and comes back only when that fails', async ({ page }) => {
  const chat = await watchCloudChat(page, { id: ID, title: TITLE, events: savedTurn(ID, 1, TURN) })
  let refuse: () => void = () => {}
  const refused = new Promise<void>((resolve) => {
    refuse = resolve
  })
  chat.answerDelete = async (route) => {
    await refused
    await route.fulfill({ status: 503, body: 'unavailable' })
  }
  await page.goto(`/#/chat/${ID}`)
  await chooseFromTitleMenu(page, 'Delete chat')
  await page.getByRole('dialog').getByRole('button', { name: 'Delete chat' }).click()
  const entry = page.getByRole('link', { name: TITLE })
  await expect(entry).toHaveCount(0)
  await expect(page.getByText('What should we work on?')).toBeVisible()
  refuse()
  await expect(page.getByText('Could not delete the chat.')).toBeVisible()
  await expect(entry).toHaveCount(1)
  chat.answerDelete = (route) => route.fulfill({ status: 204 })
  await entry.click()
  await chooseFromTitleMenu(page, 'Delete chat')
  await page.getByRole('dialog').getByRole('button', { name: 'Delete chat' }).click()
  await expect(entry).toHaveCount(0)
})
