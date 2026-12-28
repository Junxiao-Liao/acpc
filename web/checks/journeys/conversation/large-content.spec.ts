import { expect, type Page, test } from '@playwright/test'

import { openTemporaryChat } from '../../support/actions'
import { answer, mockTemporaryChat, sessionEvent } from '../../support/api'

const CHAT = '7f51986f-3f7d-4d94-b474-1f6d8b3e4a22'

const numbered = <Item>(count: number, item: (index: number) => Item): Item[] =>
  Array.from({ length: count }, (_, index) => item(index + 1))

const fenced = (language: string, body: string) => `\`\`\`${language}\n${body}\n\`\`\``

const toolCall = (toolCallId: string, more: Record<string, unknown>) => ({
  kind: 'agent_update',
  update: { sessionUpdate: 'tool_call', toolCallId, status: 'completed', ...more },
})

async function openChat(page: Page, events: Record<string, unknown>[]) {
  const asked = { kind: 'prompt_submitted', text: 'Show everything.' }
  const log = [asked, ...events, { kind: 'prompt_finished' }].map((event, index) =>
    sessionEvent(CHAT, index + 1, event),
  )
  await mockTemporaryChat(page, CHAT, () => log)
  await openTemporaryChat(page)
  return page.getByRole('list', { name: 'Transcript' })
}

const expectOnSlowComputer = expect.configure({ timeout: 20_000 })

test('large pages, tables, lists and diagrams are shown, and what is left out is counted', async ({
  page,
}) => {
  test.slow()
  const fields = Object.fromEntries(numbered(150, (index) => [`field_${index}`, index]))
  const samples = {
    html: `<h1>Report</h1>\n${numbered(2000, (index) => `<p>Paragraph ${index} ${'of the long report '.repeat(5)}</p>`).join('\n')}`,
    csv: ['name;count', ...numbered(10_321, (index) => `row ${index};${index}`)].join('\n'),
    json: JSON.stringify({ fields, readings: numbered(12_000, (index) => index) }),
    mermaid: `graph TD\n${numbered(1500, () => `%% ${'a remark '.repeat(5)}`).join('\n')}\n${numbered(510, () => 'first --> second').join('\n')}`,
  }
  const reply = Object.entries(samples).map(([language, body]) => fenced(language, body))
  await openChat(page, [answer(reply.join('\n\n'))])
  const pane = page.getByLabel(/ preview$/)
  const shown = pane.frameLocator('iframe')
  const open = (name: string) =>
    page.getByRole('button', { name: `Preview ${name}`, exact: true }).click()

  await open('HTML')
  await expectOnSlowComputer(shown.getByText(/^Paragraph 2000 /)).toBeAttached()
  await pane.getByRole('tab', { name: 'Source' }).click()
  await expectOnSlowComputer(pane.locator('pre code span').first()).toBeAttached()

  await open('CSV table')
  await expectOnSlowComputer(
    shown.getByRole('cell', { name: 'row 10000', exact: true }),
  ).toBeAttached()
  await expectOnSlowComputer(shown.locator('tfoot')).toHaveText('321 more in Source')

  await open('JSON')
  await expectOnSlowComputer(shown.getByText('fields (150)')).toBeVisible()
  await expectOnSlowComputer(shown.getByText('field_150:')).toBeAttached()
  await expectOnSlowComputer(shown.getByText('readings (12000)')).toBeAttached()
  await expectOnSlowComputer(shown.getByText('2,152 more in Source')).toBeAttached()

  await open('Mermaid')
  await expectOnSlowComputer(shown.locator('.diagram svg')).toBeVisible()
})

test('a long output is whole, and a large change has the right counts', async ({ page }) => {
  const lines = numbered(5000, (index) => `line ${index}`)
  const isChanged = (index: number) => index % 5 < 2
  const changed = lines.map((line, index) => (isChanged(index) ? `${line} is new` : line))
  const transcript = await openChat(page, [
    toolCall('build', {
      title: 'make all',
      kind: 'execute',
      rawInput: { command: 'make all' },
      content: [
        {
          type: 'content',
          content: {
            type: 'text',
            text: numbered(6000, (index) => `step ${index} of the long build`).join('\n'),
          },
        },
      ],
    }),
    toolCall('edit', {
      title: 'Edit notes.txt',
      kind: 'edit',
      content: [
        {
          type: 'diff',
          path: 'notes.txt',
          oldText: `${lines.join('\n')}\n`,
          newText: `${changed.join('\n')}\n`,
        },
      ],
    }),
  ])
  await expect(
    page.getByRole('button', { name: 'Changes 2000 lines added, 2000 removed' }),
  ).toBeVisible()
  await transcript.getByRole('button', { name: 'Ran 1 command, edited 1 file' }).click()
  await transcript.getByRole('button', { name: /make all/ }).click()
  await expect(transcript.getByText(/^step 1 of the long build/)).toBeAttached()
  await expect(transcript.getByText('Earlier output is not shown')).toHaveCount(0)
})

test('the panel can take all the room the conversation does not need', async ({ page }) => {
  await page.setViewportSize({ width: 1920, height: 900 })
  await openChat(page, [answer(fenced('csv', 'name;count\nfirst;1'))])
  await page.getByRole('button', { name: 'Preview CSV table', exact: true }).click()
  const edge = page.getByRole('separator', { name: 'Panel width' })
  const panel = page.getByRole('complementary', { name: 'CSV table preview' })
  const main = page.getByRole('main')
  const widthOf = async (part: typeof panel) => (await part.boundingBox())?.width ?? 0
  const place = await edge.boundingBox()
  if (place === null) throw new Error('the edge is not shown')
  await page.mouse.move(place.x + place.width / 2, 400)
  await page.mouse.down()
  await page.mouse.move(100, 400, { steps: 4 })
  await page.mouse.up()
  const widest = (await widthOf(main)) - 400
  expect(widest).toBeGreaterThan(1000)
  expect(await widthOf(panel)).toBe(widest)
  await expect(edge).toHaveAttribute('aria-valuemax', String(widest))
  await page.setViewportSize({ width: 1400, height: 900 })
  await expect.poll(async () => (await widthOf(main)) - (await widthOf(panel))).toBe(400)
  await page.setViewportSize({ width: 1920, height: 900 })
  await expect.poll(() => widthOf(panel)).toBe(widest)
})
