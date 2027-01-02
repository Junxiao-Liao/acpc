import { expect } from '@playwright/test'
import { openTemporaryChat } from './support/actions'
import { test } from './support/test'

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
        body: 'retry: 3600000\n: heartbeat\n\n',
      })
    gatedStreams += 1
    await streamReady
    if (!replay.some((entry) => entry.seq === resolved.seq)) replay.push(resolved)
    const body = `retry: 3600000\nid: 2\nevent: session_event\ndata: ${JSON.stringify(resolved)}\n\n`
    return route.fulfill({ contentType: 'text/event-stream', body })
  }
  await context.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session') return route.fulfill({ json: { name: 'reader' } })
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
    const second = await context.newPage()
    for (const current of [page, second]) {
      await openTemporaryChat(current)
      const region = current.getByRole('region', { name: 'Waiting for your answer' })
      await expect(region).toBeVisible()
      await expect(region.getByText('<b>Read fixture</b>')).toBeVisible()
      expect(await region.locator('b').count()).toBe(0)
      await expect(region.getByRole('button', { name: 'Allow once' })).toBeEnabled()
      await expect(region.getByRole('button', { name: 'Deny' })).toBeVisible()
      await expect(region.getByRole('button', { name: 'Dismiss' })).toBeVisible()
      await expect(
        region.getByRole('button', { name: 'Always allow in this session' }),
      ).toHaveCount(0)
    }
    expect(decisions).toEqual([])
    await page.getByRole('button', { name: 'Allow once' }).click()
    await expect.poll(() => decisions.length).toBe(1)
    expect(decisions[0]).toEqual({ decision: 'approve' })
    await expect(page.getByRole('button', { name: 'Allow once' })).toBeDisabled()
    await expect(second.getByRole('button', { name: 'Allow once' })).toBeEnabled()
    await expect(page.getByRole('region', { name: 'Waiting for your answer' })).toBeVisible()

    releaseStream()
    await expect(page.getByRole('region', { name: 'Waiting for your answer' })).toHaveCount(0)
    await expect(second.getByRole('region', { name: 'Waiting for your answer' })).toHaveCount(0)
  } finally {
    releaseStream()
  }
})
