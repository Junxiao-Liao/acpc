import { expect, type Page } from '@playwright/test'
import { asked, eventLog, finished } from '../../gallery/samples/eventLog'
import { openTemporaryChat } from '../../support/actions'
import { answer, mockTemporaryChat } from '../../support/api'
import { test } from '../../support/test'

const CHAT = 'f51986f3-5f7d-4d94-b474-1f6d8b3e4a22'
const LONG_PATH = `src/${'deeply-nested-folder/'.repeat(12)}the-last-file.ts`
const LONG_COMMAND = `cargo test ${'--package some-long-package-name '.repeat(5)}--exact`

const ended = (toolCallId: string, more: Record<string, unknown>) => ({
  kind: 'agent_update',
  update: { sessionUpdate: 'tool_call', toolCallId, status: 'completed', ...more },
})

const separated = (steps: ReturnType<typeof ended>[]) =>
  steps.flatMap((step, index) => [step, answer(`Text ${index}`)])

const CALLS = separated([
  ended('read', {
    title: 'Read src/parser.ts',
    kind: 'read',
    rawInput: { file_path: 'src/parser.ts' },
  }),
  ended('search', {
    title: 'Search',
    kind: 'search',
    rawInput: { pattern: 'parse_line', path: 'src', limit: 20 },
  }),
  ended('short', {
    title: 'bash',
    kind: 'execute',
    rawInput: { command: `bash -lc 'npm test'` },
    rawOutput: { output: 'all tests passed', exitCode: 0 },
  }),
  ended('long', {
    title: 'bash',
    kind: 'execute',
    rawInput: { command: `/bin/bash -lc "${LONG_COMMAND}"` },
    rawOutput: { output: 'long command ran', exitCode: 0 },
  }),
  ended('path', { title: 'Read', kind: 'read', rawInput: { path: LONG_PATH } }),
  ended('fields', {
    title: 'Look up',
    rawInput: { name: 'station' },
    rawOutput: { count: 3, metadata: { trace: 'nested-trace-value' } },
  }),
])

async function openChat(page: Page) {
  const events = eventLog(CHAT, [asked('t1', 'Look.'), ...CALLS, finished('t1')])
  await mockTemporaryChat(page, CHAT, () => events)
  await openTemporaryChat(page)
  const list = page.getByRole('list', { name: 'Transcript' })
  await expect(list.getByText('Text 5')).toBeVisible()
  return { list, row: (id: string) => list.locator(`[data-step$=":${id}"]`) }
}

test('an open tool row says nothing its heading already says', async ({ page }) => {
  const { row } = await openChat(page)
  await expect(row('read')).toHaveText('Read src/parser.ts')
  await expect(row('read').getByRole('button')).toHaveCount(0)

  await row('search').getByRole('button').first().click()
  await expect(row('search').getByLabel('Arguments')).toHaveText('limit: 20')

  await expect(row('short')).toContainText('Ran npm test')
  await row('short').getByRole('button').first().click()
  await expect(row('short').getByLabel('Output')).toHaveText('all tests passed')
  await expect(row('short').getByLabel('Command')).toHaveCount(0)
  await expect(row('short').getByText('npm test')).toHaveCount(1)

  await row('long').getByRole('button').first().click()
  await expect(row('long').getByLabel('Command')).toContainText(LONG_COMMAND)
  await expect(row('long').getByText('bash -lc')).toHaveCount(0)

  await row('fields').getByRole('button').first().click()
  await expect(row('fields').getByLabel('Output')).toHaveText('count: 3')
})

test('a cut heading can be opened to be read whole', async ({ page }) => {
  await page.setViewportSize({ width: 900, height: 800 })
  const { row } = await openChat(page)
  const button = row('path').getByRole('button')
  const heading = button.getByText('the-last-file.ts').first()
  await expect(button).toHaveAttribute('aria-expanded', 'false')
  await button.focus()
  await page.keyboard.press('Enter')
  await expect(button).toHaveAttribute('aria-expanded', 'true')
  await expect(button).toBeFocused()
  await expect
    .poll(() =>
      heading.evaluate((element) => {
        const line = element.parentElement ?? element
        return line.scrollWidth <= line.clientWidth && line.clientHeight > 40
      }),
    )
    .toBe(true)
  await page.keyboard.press('Enter')
  await expect(button).toHaveAttribute('aria-expanded', 'false')
})
