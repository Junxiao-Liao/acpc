import { expect, test } from '@playwright/test'
import { pendingPermissions } from '../src/hosted/auth/permissions'

function requestedCard(decisionId: string, card: Record<string, unknown>) {
  return {
    logical_session_id: 'session',
    seq: 1,
    kind: 'permission_requested',
    card: {
      decision_id: decisionId,
      title: 'Run it',
      can_approve: true,
      can_deny: true,
      can_always_this_session: true,
      ...card,
    },
  }
}

test('an approval keeps what the tool call will do', () => {
  const [detailed, older] = pendingPermissions([
    requestedCard('detailed', {
      content: [
        { type: 'command', command: { text: 'rm -rf build', omitted_characters: 12 }, cwd: '/srv' },
        { type: 'change', path: 'notes.txt', diff: { text: '-old\n+new' } },
        { type: 'arguments', tool: 'tracker · create', arguments: { text: 'title: Broken' } },
        { type: 'path', action: 'delete', path: 'a.txt' },
        { type: 'from_a_newer_version' },
        { type: 'more', items: 3 },
      ],
      always_applies_to: 'rm …',
    }),
    requestedCard('older', {}),
  ])
  expect(detailed.content).toEqual([
    { type: 'command', command: { text: 'rm -rf build', omittedCharacters: 12 }, cwd: '/srv' },
    { type: 'change', path: 'notes.txt', diff: { text: '-old\n+new', omittedCharacters: 0 } },
    {
      type: 'arguments',
      tool: 'tracker · create',
      arguments: { text: 'title: Broken', omittedCharacters: 0 },
    },
    { type: 'path', action: 'delete', path: 'a.txt' },
    { type: 'more', items: 1 },
    { type: 'more', items: 3 },
  ])
  expect(detailed.alwaysAppliesTo).toBe('rm …')
  expect(older.content).toEqual([])
})

test('a withdrawn approval is no longer pending', () => {
  const withdrawn = {
    logical_session_id: 'session',
    seq: 2,
    kind: 'permission_withdrawn',
    decision_id: 'moved-to-a-reviewer',
  }
  expect(pendingPermissions([requestedCard('moved-to-a-reviewer', {}), withdrawn])).toEqual([])
})

test('secret chat approvals post decisions and dismiss across tabs', async ({ page }) => {
  const context = page.context()
  const secret = { id: 'a3c276f4-74f9-4f39-8f67-5f9a2f8c22e1' }
  const decisionId = 'c1a1e07c-77f2-4c56-90a6-0d0f5dd5177d'
  const requested = {
    logical_session_id: secret.id,
    seq: 1,
    kind: 'permission_requested',
    card: {
      decision_id: decisionId,
      title: '<b>Read fixture</b>',
      can_approve: true,
      can_deny: true,
      can_always_this_session: false,
    },
  }
  const resolved = {
    logical_session_id: secret.id,
    seq: 2,
    kind: 'permission_resolved',
    decision_id: decisionId,
  }
  const replay: Array<typeof requested | typeof resolved> = [requested]
  const decisions: unknown[] = []
  let releaseStream: () => void = () => {}
  const streamReady = new Promise<void>((resolve) => {
    releaseStream = resolve
  })
  let gatedStreams = 0
  const fulfillSecretStream = async (route: import('@playwright/test').Route) => {
    if (gatedStreams >= 2)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    gatedStreams += 1
    await streamReady
    if (!replay.some((entry) => entry.seq === resolved.seq)) replay.push(resolved)
    const body = `retry: 60000\nid: 2\nevent: session_event\ndata: ${JSON.stringify(resolved)}\n\n`
    return route.fulfill({ contentType: 'text/event-stream', body })
  }
  await context.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (url.pathname === '/api/cloud/projects' || url.pathname === '/api/cloud/chats')
      return route.fulfill({ json: [] })
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST')
      return route.fulfill({ json: { id: secret.id } })
    if (url.pathname === `/api/secret-chats/${secret.id}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({ json: replay.filter((entry) => entry.seq > after) })
    }
    if (url.pathname === `/api/secret-chats/${secret.id}/stream`) return fulfillSecretStream(route)
    if (url.pathname === `/api/secret-chats/${secret.id}/permissions/${decisionId}`) {
      decisions.push(route.request().postDataJSON())
      return route.fulfill({ json: { status: 'resolved' } })
    }
    return route.fulfill({ status: 404 })
  })

  try {
    await page.goto('/')
    const second = await context.newPage()
    await second.goto('/')
    for (const current of [page, second]) {
      await current.getByText('More actions').click()
      await current.getByRole('button', { name: 'New Secret Chat' }).click()
      const region = current.getByRole('region', { name: 'Pending decisions' })
      await expect(region).toBeVisible()
      await expect(region.getByText('<b>Read fixture</b>')).toBeVisible()
      expect(await region.locator('b').count()).toBe(0)
      await expect(region.getByRole('button', { name: 'Approve once' })).toBeEnabled()
      await expect(region.getByRole('button', { name: 'Deny' })).toBeVisible()
      await expect(region.getByRole('button', { name: 'Cancel request' })).toBeVisible()
      await expect(region.getByRole('button', { name: 'Always this session' })).toHaveCount(0)
    }
    expect(decisions).toEqual([])
    await page.getByRole('button', { name: 'Approve once' }).click()
    await expect.poll(() => decisions.length).toBe(1)
    expect(decisions[0]).toEqual({ decision: 'approve' })
    await expect(page.getByRole('button', { name: 'Approve once' })).toBeDisabled()
    await expect(second.getByRole('button', { name: 'Approve once' })).toBeEnabled()
    await expect(page.getByRole('region', { name: 'Pending decisions' })).toBeVisible()

    releaseStream()
    await expect(page.getByRole('region', { name: 'Pending decisions' })).toHaveCount(0)
    await expect(second.getByRole('region', { name: 'Pending decisions' })).toHaveCount(0)
  } finally {
    releaseStream()
  }
})
