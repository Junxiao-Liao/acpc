import { expect, type Locator, type Page } from '@playwright/test'

export async function openTemporaryChat(page: Page) {
  await page.goto('/')
  await page.getByRole('button', { name: 'Temporary', exact: true }).click()
}

export async function chooseFromTitleMenu(page: Page, name: string) {
  await page.getByRole('heading', { level: 1 }).getByRole('button').click()
  await page.getByRole('menuitem', { name, exact: true }).click()
}

export async function openDetails(page: Page) {
  await page.getByRole('button', { name: 'Details', exact: true }).click()
  const details = page.getByLabel('Conversation details')
  await expect(details).toBeVisible()
  return details
}

export async function chooseFromAccountMenu(page: Page, name: string) {
  await page.getByRole('button', { name: /^Account/ }).click()
  await page.getByRole('menuitem', { name, exact: true }).click()
}

export async function sendByEnter(text: Locator) {
  const form = text.page().locator('form').filter({ has: text })
  await expect(form.getByRole('button', { name: 'Send', exact: true })).toBeEnabled()
  await text.press('Enter')
}

const takesKeys = (card: Locator) =>
  card
    .locator('button, input, [role=radio]')
    .first()
    .evaluate((control) =>
      control.dispatchEvent(
        new KeyboardEvent('keydown', { key: ' ', bubbles: true, cancelable: true }),
      ),
    )

export async function untilKeysAnswer(card: Locator) {
  await expect
    .poll(() => takesKeys(card), { message: 'the card takes an answer by key' })
    .toBe(true)
}

export async function watchFocusedFields(page: Page) {
  await page.evaluate(() => {
    const watched = window as unknown as { focusedFields: string[] }
    watched.focusedFields = []
    document.addEventListener('focusin', ({ target }) => {
      if (target instanceof HTMLTextAreaElement) watched.focusedFields.push(target.placeholder)
    })
  })
  return () => page.evaluate(() => (window as unknown as { focusedFields: string[] }).focusedFields)
}

export async function openSearch(page: Page) {
  const search = page.getByRole('dialog', { name: 'Search' })
  await expect(async () => {
    await page.keyboard.press('Control+k')
    await expect(search).toBeVisible({ timeout: 500 })
  }).toPass()
  return search
}

export async function selectText(place: Locator, text: string) {
  await place.evaluate((element, wanted) => {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT)
    for (let node = walker.nextNode(); node !== null; node = walker.nextNode()) {
      const start = node.textContent?.indexOf(wanted) ?? -1
      if (start === -1) continue
      node.parentElement?.scrollIntoView({ block: 'center' })
      document.getSelection()?.setBaseAndExtent(node, start, node, start + wanted.length)
      return
    }
    throw new Error(`"${wanted}" is not on the page`)
  }, text)
}

export async function replyTo(page: Page, place: Locator, text: string) {
  await selectText(place, text)
  await page.getByRole('button', { name: 'Reply', exact: true }).click()
}
