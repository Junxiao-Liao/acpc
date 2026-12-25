import { expect, type Page } from '@playwright/test'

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
