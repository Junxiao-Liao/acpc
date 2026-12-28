import type { Page } from '@playwright/test'

import { replyTo, selectText } from '../support/actions'
import { watchLocalHost } from '../support/localHost'
import { openWorkerRows } from '../support/workers'
import { runningConversation } from './samples/conversations'
import { SESSION_IDS } from './samples/desktop'
import { answered, eventLog } from './samples/eventLog'

export type Prepare = (page: Page) => Promise<void>

export const nothing: Prepare = async () => {}

export const isPhone = (page: Page) => (page.viewportSize()?.width ?? 0) < 768

export const showSidebar: Prepare = async (page) => {
  if (isPhone(page)) await page.getByRole('button', { name: 'Open navigation' }).click()
  await page.getByRole('complementary', { name: 'Sidebar' }).waitFor()
}

export const press =
  (name: string | RegExp): Prepare =>
  (page) =>
    page.getByRole('button', { name }).first().click()

export const openMenu =
  (name: string | RegExp): Prepare =>
  async (page) => {
    await press(name)(page)
    await page.getByRole('menu').waitFor()
  }

export const openModels: Prepare = async (page) => {
  await press(/^Model/)(page)
  await page.getByPlaceholder('Search models').waitFor()
}

export const inTurn =
  (...steps: Prepare[]): Prepare =>
  async (page) => {
    for (const step of steps) await step(page)
  }

export const search =
  (text: string): Prepare =>
  async (page) => {
    await page.keyboard.press('Control+k')
    await page.getByRole('dialog').getByRole('combobox').fill(text)
  }

export const addKeyForAnthropic: Prepare = async (page) => {
  await page.getByRole('button', { name: 'Add key', exact: true }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Anthropic' }).click()
}

export const enterWrongPassword: Prepare = async (page) => {
  await page.getByLabel('Name').fill('reader')
  await page.getByRole('textbox', { name: 'Password' }).fill('not the password')
  await page.getByRole('button', { name: 'Sign in' }).click()
  await page.getByRole('alert').getByText('wrong').waitFor()
}

export const openTitleMenu: Prepare = async (page) => {
  await page.getByRole('heading', { level: 1 }).getByRole('button').click()
  await page.getByRole('menu').waitFor()
}

export const openWorker =
  (name: string): Prepare =>
  async (page) => {
    const rows = await openWorkerRows(page)
    await rows.filter({ hasText: name }).first().getByRole('button').click()
    await page.getByRole('list', { name: 'Conversation of the worker' }).waitFor()
  }

export const openWorkerMenu: Prepare = async (page) => {
  await page.getByRole('heading', { name: 'parser', exact: true }).getByRole('button').click()
  await page.getByRole('menu').waitFor()
}

export const openPreview =
  (tab: 'Preview' | 'Source', kind = 'HTML'): Prepare =>
  async (page) => {
    await press(`Preview ${kind}`)(page)
    if (tab === 'Source') await page.getByRole('tab', { name: tab }).click()
    else await previewShown(page)
  }

export const openSteps: Prepare = async (page) => {
  const groups = page.getByRole('list', { name: 'Transcript' })
  await groups.getByRole('button', { name: 'Ran 2 commands, edited 1 file' }).click()
  await groups.getByRole('button', { name: /^Edited/ }).click()
  await groups
    .getByRole('button', { name: /^Ran cargo test/ })
    .first()
    .click()
}

export const typeMessage =
  (text: string): Prepare =>
  (page) =>
    page.getByLabel('Message').pressSequentially(text)

export const openProjectModels: Prepare = async (page) => {
  await page
    .getByRole('button', { name: /^Model/ })
    .last()
    .click()
  await page.getByPlaceholder('Search models').waitFor()
}

export const enterRemotePassword: Prepare = async (page) => {
  await press(/^Remote control/)(page)
  await page.getByRole('dialog').getByLabel('Password', { exact: true }).fill('a long password')
}

export const refuseRemoteControl: Prepare = async (page) => {
  await enterRemotePassword(page)
  await page.getByRole('dialog').getByRole('button', { name: 'Sign in' }).click()
  await page.getByText('The name or the password is wrong.').waitFor()
}

export const harnessesChecked: Prepare = async (page) => {
  await page.getByText('Needs sign-in').waitFor()
}

export const addOwnCommand: Prepare = async (page) => {
  await press('Add harness')(page)
  await press('Use your own command')(page)
  await page.getByLabel('Command').fill('qwen-code --acp')
  await press('More options')(page)
  await page.getByRole('dialog').getByRole('button', { name: 'Add' }).click()
  await page.getByText('This command does not answer').waitFor()
}

export const connectToServer: Prepare = async (page) => {
  await press('Connect to a server')(page)
  await page.getByLabel('Web address').fill('http://acpc.example.com')
  await page.getByRole('button', { name: 'Connect', exact: true }).click()
  await page.getByText('Enter a web address such as acpc.example.com.').waitFor()
}

export const threeTiers: Prepare = async (page) => {
  await page.getByRole('radio', { name: '3 tiers' }).click()
  await page.getByText('Saved').waitFor()
}

export const choose =
  (name: string): Prepare =>
  (page) =>
    page.getByRole('menuitem', { name }).click()

export const searchModels =
  (text: string): Prepare =>
  async (page) => {
    await openModels(page)
    await page.getByPlaceholder('Search models').fill(text)
  }

const previewShown: Prepare = (page) =>
  page.frameLocator('iframe').locator('body > *').first().waitFor()

export const openFile = (name: string | RegExp): Prepare => inTurn(press(name), previewShown)

export const openFileSlowly: Prepare = async (page) => {
  await page.route(/ArtifactContent/, () => {})
  await press('station-codes.csv')(page)
  await page.getByRole('status').filter({ hasText: 'Loading' }).waitFor()
}

export const writeAnswer: Prepare = async (page) => {
  const host = await watchLocalHost(page)
  const id = SESSION_IDS.running
  await page.evaluate((address) => {
    location.hash = address
  }, `#/session/${id}`)
  await page.getByRole('list', { name: 'Transcript' }).waitFor()
  const known = runningConversation(id).length
  const text =
    'The check fails for the right reason. Two things are left:\n\n1. **Trim once while parsing**, so that the stored row and the parsed row are the same.\n2. **Run the three nights again**, see [the list of nig'
  const [event] = eventLog(id, [answered('message-9', text)])
  await host.send([{ ...event, seq: event.seq + known }])
  await page.getByText('the list of nig').waitFor()
}

export const quoteOfAnswer: Prepare = async (page) => {
  const answer = page.getByRole('list', { name: 'Transcript' })
  await replyTo(page, answer, 'trims once, right where a line is parsed')
  await page.getByLabel('Message', { exact: true }).fill('Is that also true for old files?')
  await replyTo(page, answer, 'both sides see the same text')
  await selectText(answer, 'A renamed station is written as a change of its row')
  await page.getByRole('button', { name: 'Reply', exact: true }).waitFor()
}

export const chooseLargeFile: Prepare = async (page) => {
  await page.getByRole('button', { name: 'Add file' }).click()
  await page
    .getByRole('dialog')
    .locator('input[type=file]')
    .setInputFiles({
      name: 'all-stops.txt',
      mimeType: 'text/plain',
      buffer: Buffer.from('x'.repeat(3.4 * 1024 * 1024)),
    })
  await page.getByText(/^Larger than/).waitFor()
}
