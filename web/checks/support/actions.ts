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
