import { expect } from '@playwright/test'
import { openTemporaryChat } from './support/actions'
import { eventStream, mockTemporaryChat, sessionEvent } from './support/api'
import { test } from './support/test'
import { openWorkerRows, workerHistory } from './support/workers'

const ROOT = '7f51986f-3f7d-4d94-b474-1f6d8b3e4a11'
const SOON = 1000
const PHONE = { width: 390, height: 844 }
const RUNNING = { state: 'running' }
const QUEUED = {
  state: 'queued',
  limit: { harnessId: 'codex', modelId: null, maxConcurrent: 1 },
}
const RESTING = {
  state: 'queued',
  until_ms: new Date().setHours(23, 59, 0, 0),
  reason: 'limit_reached',
}
const ended = (stopReason: string) => ({ state: 'idle', stopReason })
const { chunk, message, update, worker } = workerHistory(ROOT)

function heldStream(events: ReturnType<typeof sessionEvent>[]) {
  let release: () => void = () => {}
  const released = new Promise<void>((resolve) => {
    release = resolve
  })
  let pending = events
  return {
    release: () => release(),
    stream: async (route: import('@playwright/test').Route) => {
      await released
      const next = pending
      pending = []
      await route.fulfill(eventStream(next))
    },
  }
}

test('worker rows tell how each worker ended, and a failure leads to its failed step', async ({
  page,
}) => {
  const initial = [
    sessionEvent(ROOT, 1, { kind: 'prompt_submitted', text: 'Run worker status fixture.' }),
    worker(2, 'alpha-worker', 'alpha', 1, RUNNING),
    message(3, 'alpha-worker', ROOT, 'alpha-worker', 'Inspect alpha.'),
    worker(4, 'beta-worker', 'beta', 2, QUEUED, {
      harness_id: 'codex',
      model_id: 'provider/a-model-with-a-name-that-is-wider-than-a-phone',
    }),
    worker(5, 'gamma-worker', 'gamma', 3, RUNNING),
    message(6, 'gamma-worker', ROOT, 'gamma-worker', 'Inspect gamma.'),
  ]
  const followup = [
    update(7, 'gamma-worker', {
      sessionUpdate: 'tool_call',
      toolCallId: 'gamma-tool',
      title: 'Read gamma files',
      status: 'in_progress',
    }),
    update(8, 'alpha-worker', {
      sessionUpdate: 'tool_call',
      toolCallId: 'alpha-tool',
      title: 'tar -tf alpha.tar',
      kind: 'execute',
      rawInput: { command: 'tar -tf alpha.tar' },
      status: 'failed',
      content: [
        { type: 'content', content: { type: 'text', text: 'first line\nunexpected end of file' } },
      ],
    }),
    message(9, ROOT, 'alpha-worker', ROOT, 'alpha failure details'),
    worker(10, 'alpha-worker', 'alpha', 1, ended('error')),
    worker(11, 'beta-worker', 'beta', 2, ended('cancelled')),
    update(12, 'gamma-worker', {
      sessionUpdate: 'tool_call_update',
      toolCallId: 'gamma-tool',
      status: 'completed',
    }),
    worker(13, 'gamma-worker', 'gamma', 3, ended('end_turn')),
  ]
  const held = heldStream(followup)
  await mockTemporaryChat(page, ROOT, () => initial, held.stream)
  await openTemporaryChat(page)

  const rows = await openWorkerRows(page)
  await expect(rows.nth(0)).toContainText('Running')
  await expect(rows.nth(1)).toContainText('Queued')
  await expect(rows.nth(1)).not.toContainText(/\d+[smh]$/)
  const anchors = page
    .getByRole('list', { name: 'Transcript' })
    .getByRole('region', { name: 'Workers' })
    .getByRole('listitem')
  await expect(rows.nth(1)).toContainText('Waiting for a free place · 1 at once')
  await expect(anchors.nth(1)).not.toContainText('Waiting for a free place')
  await expect(page.getByRole('button', { name: 'Workers: 2 running', exact: true })).toBeVisible()
  await page.setViewportSize(PHONE)
  await expect
    .poll(async () => {
      const row = await rows.nth(1).boundingBox()
      return (row?.x ?? PHONE.width) + (row?.width ?? 0)
    })
    .toBeLessThanOrEqual(PHONE.width)
  await page.setViewportSize({ width: 1280, height: 720 })

  held.release()
  await expect(rows.nth(0)).toContainText('alpha')
  await expect(rows.nth(0)).toContainText('Failed')
  await expect(rows.nth(1)).toContainText('beta')
  await expect(rows.nth(1)).toContainText('Cancelled')
  await expect(rows.nth(2)).toContainText('gamma')
  await expect(rows.nth(2)).toContainText('Done')
  await expect(page.getByRole('button', { name: 'Workers: 1 failed', exact: true })).toBeVisible()

  await expect(anchors.nth(0)).toContainText('alpha')
  await expect(anchors.nth(1)).toContainText('beta')
  await expect(rows.nth(2)).toContainText('Inspect gamma.')
  await expect(anchors.nth(2)).toContainText('gamma')
  await expect(anchors.nth(2)).not.toContainText('Inspect gamma.')
  await expect(anchors.nth(2)).not.toContainText('Read gamma files')
  await anchors.first().click()
  const alpha = page.getByLabel('Worker alpha')
  await expect(alpha).toContainText('Failed')
  await expect(alpha).toContainText('alpha failure details')
  await expect(alpha.getByRole('alert')).toContainText('unexpected end of file')
  await alpha.getByRole('button', { name: 'Show the failed step' }).click()
  const failedStep = alpha.getByRole('button', { name: /tar -tf alpha.tar/ })
  await expect(failedStep).toBeFocused()
  await expect(failedStep).toHaveAttribute('aria-expanded', 'true')
  await alpha.getByRole('button', { name: 'Close' }).click()
  await expect(alpha).toHaveCount(0)
  await anchors.nth(2).click()
  await expect(page.getByLabel('Worker gamma')).toContainText('Read gamma files')
})

test('a worker whose agent reached a limit says until when it waits', async ({ page }) => {
  await mockTemporaryChat(page, ROOT, () => [
    worker(1, 'alpha-worker', 'alpha', 1, RUNNING),
    worker(2, 'alpha-worker', 'alpha', 1, RESTING),
  ])
  await openTemporaryChat(page)
  const rows = await openWorkerRows(page)
  await expect(rows.first()).toContainText('Queued')
  await expect(rows.first()).toContainText('Until 23:59 · limit reached')
})

test('a worker row says the last thing the worker wrote, however much that was', async ({
  page,
}) => {
  await mockTemporaryChat(page, ROOT, () => [
    sessionEvent(ROOT, 1, { kind: 'prompt_submitted', text: 'Go.' }),
    worker(2, 'alpha-worker', 'alpha', 1, RUNNING),
    chunk(3, 'alpha-worker', 'notes', `Reading the plan.\n${'A long thought. '.repeat(200)}`),
    chunk(4, 'alpha-worker', 'notes', '\nComparing the last two tables.\n'),
  ])
  await openTemporaryChat(page)
  const row = (await openWorkerRows(page)).first()
  await expect(row).toContainText('Comparing the last two tables.')
  await expect(row).not.toContainText('Reading the plan.')
  const transcript = page.getByRole('list', { name: 'Transcript' })
  await expect(transcript.getByRole('region', { name: 'Workers' })).toContainText('alpha')
  await expect(transcript).not.toContainText('Comparing the last two tables.')
})

test('time in the queue is not counted as working time', async ({ page }) => {
  const initial = [sessionEvent(ROOT, 1, { kind: 'prompt_submitted', text: 'Go.' })]
  const first = [
    worker(2, 'interrupted-worker', 'interrupted', 1, RUNNING),
    worker(3, 'resumed-worker', 'resumed', 2, RUNNING),
    worker(4, 'resumed-worker', 'resumed', 2, ended('end_turn')),
    worker(5, 'waiting-worker', 'waiting', 3, QUEUED),
    worker(6, 'interrupted-worker', 'interrupted', 1, QUEUED),
    worker(7, 'resumed-worker', 'resumed', 2, QUEUED),
  ]
  const held = heldStream([
    worker(8, 'interrupted-worker', 'interrupted', 1, RUNNING),
    worker(9, 'resumed-worker', 'resumed', 2, RUNNING),
    worker(10, 'waiting-worker', 'waiting', 3, ended('cancelled')),
  ])
  await page.clock.install()
  let connected = false
  await mockTemporaryChat(
    page,
    ROOT,
    () => initial,
    async (route) => {
      if (connected) return held.stream(route)
      connected = true
      await route.fulfill(eventStream(first, SOON))
    },
  )
  await openTemporaryChat(page)

  const rows = await openWorkerRows(page)
  await expect(rows).toHaveCount(3)
  for (const index of [0, 1, 2]) {
    await expect(rows.nth(index)).toContainText('Queued')
    await expect(rows.nth(index)).not.toContainText(/\d+[smh]$/)
  }
  await page.clock.fastForward(5 * 60_000)
  held.release()
  await expect(rows.nth(0)).toContainText('Running')
  await expect(rows.nth(0)).toContainText(/5m$/)
  await expect(rows.nth(1)).toContainText(/\d+s$/)
  await expect(rows.nth(2)).toContainText('Cancelled')
  await expect(rows.nth(2)).not.toContainText(/\d+[smh]$/)
})
