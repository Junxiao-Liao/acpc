import { expect, test } from '@playwright/test'

test('recovers an expired work cursor once from a verified bridge snapshot', async ({ page }) => {
  const work = {
    id: '66666666-6666-4666-8666-666666666666',
    title: 'Long local work',
    harness: 'lh',
    cwd: '/work/repo',
    origin: 'local',
    active: true,
    created_at_ms: 30,
    controls: { models: [], commands: [], supports_research: false },
  }
  const decisionId = '77777777-7777-4777-8777-777777777777'
  const state = [
    {
      logical_session_id: work.id,
      seq: 1,
      kind: 'permission_requested',
      card: {
        decision_id: decisionId,
        title: 'Approve the retained decision',
        can_approve: true,
        can_deny: true,
        can_always_this_session: false,
      },
    },
  ]
  const tail = [
    { logical_session_id: work.id, seq: 4095, kind: 'prompt_submitted', text: 'continue the long task' },
    {
      logical_session_id: work.id,
      seq: 4096,
      kind: 'agent_update',
      update: { sessionUpdate: 'agent_message', messageId: 'snapshot-answer', content: [{ type: 'text', text: 'Snapshot tail answer' }] },
    },
    { logical_session_id: work.id, seq: 4097, kind: 'prompt_finished' },
  ]
  let snapshotRequests = 0
  const streamCursors: number[] = []
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session') return route.fulfill({ json: { email: 'ops@example.test' } })
    if (url.pathname === '/api/cloud/projects') return route.fulfill({ json: [] })
    if (url.pathname === '/api/cloud/chats') return route.fulfill({ json: [] })
    if (url.pathname === '/api/works' && route.request().method() === 'GET') return route.fulfill({ json: [work] })
    if (url.pathname === `/api/works/${work.id}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({ json: tail.filter((entry) => entry.seq > after) })
    }
    if (url.pathname === `/api/works/${work.id}/snapshot`) {
      snapshotRequests += 1
      return route.fulfill({
        json: {
          version: 1,
          logical_session_id: work.id,
          head: 4097,
          floor: 4095,
          state,
          events: tail,
        },
      })
    }
    if (url.pathname === `/api/works/${work.id}/stream`) {
      streamCursors.push(Number(url.searchParams.get('after_seq') ?? 0))
      return route.fulfill({ contentType: 'text/event-stream', body: 'retry: 60000\n: heartbeat\n\n' })
    }
    if (url.pathname === '/api/cloud/catalog/changes') {
      return route.fulfill({ contentType: 'text/event-stream', body: ': fixture\n\n' })
    }
    return route.fulfill({ status: 404 })
  })

  await page.goto('/')
  await page.getByRole('button', { name: /Long local work/ }).click()
  await expect(page.getByText('Earlier history unavailable.')).toBeVisible()
  await expect(page.getByText('Snapshot tail answer')).toBeVisible()
  await expect(page.getByText('Approve the retained decision')).toBeVisible()
  await expect.poll(() => snapshotRequests).toBe(1)
  await expect.poll(() => streamCursors.at(-1)).toBe(4097)
})
