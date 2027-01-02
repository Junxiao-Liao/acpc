import { expect, type Locator } from '@playwright/test'
import { agentUpdate, asked, eventLog, finished } from '../../gallery/samples/eventLog'
import { openTemporaryChat } from '../../support/actions'
import { answer, mockTemporaryChat } from '../../support/api'
import { expectNoSidewaysScroll } from '../../support/pageChecks'
import { pngPicture } from '../../support/picture'
import { test } from '../../support/test'

const CHAT = 'f51986f3-5f7d-4d94-b474-1f6d8b3e4a33'
const BLUE = pngPicture(320, 200, [40, 90, 200])
const GREEN = pngPicture(200, 320, [40, 160, 90])
const SCRIPT_PICTURE = Buffer.from('<svg onload="alert(1)"/>').toString('base64')

const picture = (data: string, more: Record<string, unknown> = {}) => ({
  type: 'content',
  content: { type: 'image', mimeType: 'image/png', data, ...more },
})

const READ = agentUpdate({
  sessionUpdate: 'tool_call',
  toolCallId: 'read',
  title: 'Read shots/start%20page.png',
  kind: 'read',
  status: 'completed',
  rawInput: { file_path: 'shots/start page.png' },
  content: [
    picture(BLUE, { uri: 'file:///work/shots/start%20page.png' }),
    picture(BLUE, { uri: 'file:///work/shots/start%20page.png' }),
    { type: 'image', mime_type: 'image/png', data: GREEN },
    picture(SCRIPT_PICTURE, { mimeType: 'image/svg+xml' }),
  ],
})

const DRAWN = agentUpdate({
  sessionUpdate: 'tool_call',
  toolCallId: 'draw',
  title: 'mcp__charts__draw',
  status: 'completed',
  rawOutput: { content: [{ type: 'image', mimeType: 'image/png', data: GREEN }] },
})

const widthOf = (image: Locator) =>
  image.evaluate((element) => (element instanceof HTMLImageElement ? element.naturalWidth : 0))

test('pictures of a tool are shown small and open large', async ({ page }) => {
  const events = eventLog(CHAT, [
    asked('t1', 'Look at the page.'),
    READ,
    answer('A start page.'),
    DRAWN,
    answer('A chart.'),
    finished('t1'),
  ])
  await mockTemporaryChat(page, CHAT, () => events)
  await openTemporaryChat(page)
  const list = page.getByRole('list', { name: 'Transcript' })
  const thumbnail = list.getByRole('button', { name: 'Open start page.png' })
  await expect(thumbnail).toBeVisible()
  await expect(list.locator('img')).toHaveCount(2)
  await expect.poll(() => widthOf(thumbnail.locator('img'))).toBe(320)
  await expect(list).not.toContainText(BLUE.slice(0, 40))

  await thumbnail.press('Enter')
  const large = page.getByRole('dialog', { name: 'start page.png' })
  await expect(large).toContainText('320 × 200')
  await expect(large).toContainText('1 of 2')
  await expect.poll(() => widthOf(large.getByRole('img'))).toBe(320)
  const download = page.waitForEvent('download')
  await large.getByRole('button', { name: 'Download' }).click()
  expect((await download).suggestedFilename()).toBe('start page.png')

  await page.keyboard.press('ArrowRight')
  const second = page.getByRole('dialog', { name: 'Image 2' })
  await expect(second).toContainText('200 × 320')
  await page.keyboard.press('ArrowLeft')
  await expect(large).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(thumbnail).toBeFocused()

  const drawn = list.getByRole('button', { name: /Draw from charts/ })
  await expect(drawn).toHaveAttribute('aria-expanded', 'false')
  await drawn.click()
  await expect(list.locator('img')).toHaveCount(3)
  await page.setViewportSize({ width: 390, height: 844 })
  await expectNoSidewaysScroll(page)
})
