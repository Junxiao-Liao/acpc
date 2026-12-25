import type { Page } from '@playwright/test'

import { openWorkerRows } from '../support/workers'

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

export const enterEmail: Prepare = async (page) => {
  await page.getByLabel('Email address').fill('reader@example.test')
  await page.getByRole('button', { name: 'Send code' }).click()
  await page.getByLabel('Verification code').fill('418')
}

export const enterWrongCode: Prepare = async (page) => {
  await enterEmail(page)
  await page.getByLabel('Verification code').fill('418207')
  await page.getByRole('alert').waitFor()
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
    else await page.frameLocator('iframe').locator('body > *').first().waitFor()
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

export const askForRemoteCode: Prepare = async (page) => {
  await press(/^Remote control/)(page)
  await page.getByRole('button', { name: 'Send code' }).click()
  await page.getByLabel('Verification code').waitFor()
}

export const refuseRemoteControl: Prepare = async (page) => {
  await askForRemoteCode(page)
  await page.getByLabel('Verification code').fill('418207')
  await page.getByText('This code is wrong or has expired.').waitFor()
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
  await page.getByLabel('Server address').fill('http://acpc.example.com')
  await page.getByRole('button', { name: 'Connect', exact: true }).click()
  await page.getByText('Enter an https address without a path.').waitFor()
}

export const threeTiers: Prepare = async (page) => {
  await page.getByRole('radio', { name: '3 tiers' }).click()
  await page.getByText('Saved').waitFor()
}
