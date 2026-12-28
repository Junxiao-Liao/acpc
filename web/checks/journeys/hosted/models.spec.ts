import { expect, test } from '@playwright/test'

import { openHostedPage } from '../../gallery/hostedPage'
import { MY_MODELS, WAITING_SIGN_IN } from '../../gallery/samples/serverModels'

test('a person adds a key of their own', async ({ page }) => {
  await openHostedPage(page, {}, '/#/settings/my-models')
  await page.route('**/api/my-harnesses/keys/anthropic', (route) => {
    expect(route.request().method()).toBe('PUT')
    expect(route.request().postDataJSON()).toEqual({ key: 'a-made-up-key' })
    const providers = MY_MODELS.providers.map((provider) =>
      provider.id === 'anthropic' ? { ...provider, has_key: true } : provider,
    )
    return route.fulfill({ json: { ...MY_MODELS, providers } })
  })
  await page.getByRole('button', { name: 'Add key', exact: true }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByRole('searchbox').fill('anthro')
  await dialog.getByRole('button', { name: 'Anthropic' }).click()
  await expect(dialog.getByLabel('Key', { exact: true })).toHaveAttribute('type', 'password')
  await dialog.getByLabel('Key', { exact: true }).fill(' a-made-up-key ')
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(dialog).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'More for Anthropic' })).toBeVisible()
})

test('models are chosen one by one and by rule', async ({ page }) => {
  await openHostedPage(page, {}, '/#/settings/my-models')
  let saved: unknown = null
  await page.route('**/api/my-harnesses/opencode/rules', (route) => {
    saved = route.request().postDataJSON()
    return route.fulfill({ json: MY_MODELS })
  })
  await page.getByRole('button', { name: 'Choose models of OpenCode' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByRole('radio', { name: 'Only chosen' }).click()
  await expect(dialog.getByRole('button', { name: 'Save' })).toBeDisabled()
  const search = dialog.getByRole('searchbox')
  await search.fill('qwen')
  await dialog.getByRole('button', { name: 'openrouter/qwen/coder-large', exact: true }).click()
  await search.fill('openrouter/*:free')
  await dialog.getByRole('button', { name: 'Add rule openrouter/*:free' }).click()
  await expect(dialog.getByText('15 models')).toBeVisible()
  await dialog.getByRole('button', { name: 'Save' }).click()
  await expect(dialog).toHaveCount(0)
  expect(saved).toEqual({ rules: ['openrouter/qwen/coder-large', 'openrouter/*:free'] })
})

test('a person signs in with a subscription by pasting its code', async ({ page }) => {
  await openHostedPage(page, {}, '/#/settings/my-models')
  let sent: unknown = null
  await page.route('**/api/my-harnesses/agy/sign-ins/google/**', (route) => {
    if (route.request().url().endsWith('/answer')) {
      sent = route.request().postDataJSON()
      return route.fulfill({ status: 202 })
    }
    const status = sent === null ? WAITING_SIGN_IN : { state: 'succeeded', message: 'Signed in' }
    return route.request().method() === 'DELETE'
      ? route.fulfill({ status: 204 })
      : route.fulfill({ json: status })
  })
  await page.getByRole('button', { name: 'Sign in to Google' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByRole('link', { name: 'Open sign-in page' })).toHaveAttribute(
    'href',
    WAITING_SIGN_IN.url,
  )
  await dialog.getByRole('textbox').fill(' code-from-the-page ')
  await dialog.getByRole('button', { name: 'Continue' }).click()
  await expect(dialog).toHaveCount(0)
  expect(sent).toEqual({ text: 'code-from-the-page' })
})
