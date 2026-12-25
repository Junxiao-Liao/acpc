import { expect, test } from '@playwright/test'

const ROOT = '6f51986f-3f7d-4d94-b474-1f6d8b3e4a11'
const EMPTY_LISTS = new Set([
  '/api/cloud/projects',
  '/api/cloud/chats',
  '/api/works',
  '/api/attention',
])
const RUNNING = { state: 'running' }
const DONE = { state: 'idle', stopReason: 'end_turn' }
const QUEUED = {
  state: 'queued',
  limit: { harnessId: 'codex', modelId: null, maxConcurrent: 1 },
}

type Entry = { seq: number }

function subagent(seq: number, name: string, spawnSeq: number, state: Record<string, unknown>) {
  return {
    logical_session_id: ROOT,
    seq,
    kind: 'orchestration_update',
    session_id: ROOT,
    update: {
      sessionUpdate: 'subagent_update',
      sessionId: `${name}-worker`,
      title: name,
      state,
      parent_session_id: ROOT,
      tier: 'worker',
      worker_name: name,
      spawn_seq: spawnSeq,
    },
  }
}

function stream(entries: Entry[]) {
  const frames = entries.map(
    (entry) => `id: ${entry.seq}\nevent: session_event\ndata: ${JSON.stringify(entry)}\n\n`,
  )
  return {
    contentType: 'text/event-stream',
    body: `retry: 60000\n: heartbeat\n\n${frames.join('')}`,
  }
}

test('time in the queue is not counted as working time', async ({ page }) => {
  const initial: Entry[] = [
    { seq: 1, logical_session_id: ROOT, kind: 'prompt_submitted', text: 'Go.' } as Entry,
    subagent(2, 'interrupted', 1, RUNNING),
    subagent(3, 'resumed', 2, RUNNING),
    subagent(4, 'resumed', 2, DONE),
    subagent(5, 'waiting', 3, QUEUED),
    subagent(6, 'interrupted', 1, QUEUED),
    subagent(7, 'resumed', 2, QUEUED),
  ]
  const followup = [
    subagent(8, 'interrupted', 1, RUNNING),
    subagent(9, 'resumed', 2, RUNNING),
    subagent(10, 'waiting', 3, { state: 'idle', stopReason: 'cancelled' }),
  ]
  let release: () => void = () => {}
  const released = new Promise<void>((resolve) => {
    release = resolve
  })
  let pending = followup
  await page.clock.install()
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST')
      return route.fulfill({ json: { id: ROOT } })
    if (url.pathname === `/api/secret-chats/${ROOT}/events`)
      return route.fulfill({
        json: initial.filter((entry) => entry.seq > Number(url.searchParams.get('after_seq') ?? 0)),
      })
    if (url.pathname === `/api/secret-chats/${ROOT}/stream`) {
      await released
      const entries = pending
      pending = []
      return route.fulfill(stream(entries))
    }
    if (url.pathname.endsWith('/changes')) return route.fulfill(stream([]))
    if (EMPTY_LISTS.has(url.pathname)) return route.fulfill({ json: [] })
    return route.fulfill({ status: 404 })
  })

  await page.goto('/')
  await page.getByText('More actions').click()
  await page.getByRole('button', { name: 'New Secret Chat' }).click()
  const rows = page.getByRole('region', { name: 'Worker crew' }).locator('.crew-row')
  await expect(rows).toHaveCount(3)
  for (const index of [0, 1, 2]) {
    await expect(rows.nth(index)).toContainText('Queued')
    await expect(rows.nth(index).locator('.worker-elapsed')).toHaveText('')
  }
  await page.clock.fastForward(5 * 60_000)
  release()
  await expect(rows.nth(0)).toContainText('Running')
  await expect(rows.nth(0).locator('.worker-elapsed')).toHaveText('5m')
  await expect(rows.nth(1).locator('.worker-elapsed')).toHaveText(/^\d+s$/)
  await expect(rows.nth(2)).toContainText('Cancelled')
  await expect(rows.nth(2).locator('.worker-elapsed')).toHaveText('')
})
