import { expect, type Page, test } from '@playwright/test'

import { openDesktopPage } from '../gallery/desktopPage'
import { SESSION_IDS } from '../gallery/samples/desktop'
import { expectNoSidewaysScroll } from '../support/pageChecks'

const waiting = (page: Page) => page.getByRole('region', { name: 'Waiting for your answer' })

test('a request for a tool names the tool and keeps its raw name in the card', async ({ page }) => {
  await openDesktopPage(page, {}, `#/session/${SESSION_IDS.several}`)
  const card = waiting(page)
  await expect(card.getByRole('heading')).toHaveText('Edit src/stations.rs?')
  await card.getByRole('button', { name: 'Next request' }).click()
  await expect(card.getByRole('heading')).toHaveText('Use Send message from chat?')
  await expect(card.getByText('mcp__chat__send_message')).toBeVisible()
})

for (const size of [
  { width: 375, height: 553 },
  { width: 320, height: 568 },
])
  test(`a question keeps its buttons and its count in view at ${size.width}x${size.height}`, async ({
    page,
  }) => {
    await page.setViewportSize(size)
    await openDesktopPage(page, {}, `#/session/${SESSION_IDS.question}`)
    const card = waiting(page)
    const next = card.getByRole('button', { name: 'Next', exact: true })
    for (const control of [
      next,
      card.getByRole('button', { name: 'Decline' }),
      card.getByText('1 of 3'),
    ])
      await expect(control).toBeInViewport({ ratio: 1 })
    const last = card.getByRole('radio', { name: 'As a file' })
    await last.scrollIntoViewIfNeeded()
    await last.click()
    await expect(last).toBeInViewport({ ratio: 1 })
    await expectNoSidewaysScroll(page)
    await next.click()
    await expect(card.getByText('2 of 3')).toBeInViewport({ ratio: 1 })
  })
