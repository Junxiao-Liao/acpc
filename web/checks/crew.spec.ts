import { expect, test } from '@playwright/test'

test('shows root replies, tree crew details, scoped cost, worker origin, and dark mode', async ({
  page,
}) => {
  const secret = { id: '8f51986f-3f7d-4d94-b474-1f6d8b3e4a11' }
  const root = secret.id
  const middle = 'middle-projection-1'
  const worker = 'worker-projection-1'
  const decisionId = '9f51986f-3f7d-4d94-b474-1f6d8b3e4a11'
  const event = (seq: number, value: Record<string, unknown>) => ({
    logical_session_id: root,
    seq,
    ...value,
  })
  const events = [
    event(1, { kind: 'prompt_submitted', text: 'Inspect the branch.' }),
    event(2, {
      kind: 'orchestration_update',
      session_id: root,
      update: {
        sessionUpdate: 'agent_message_chunk',
        messageId: 'lead-message',
        content: { type: 'text', text: 'Lead root ' },
      },
    }),
    event(3, {
      kind: 'orchestration_update',
      session_id: root,
      update: {
        sessionUpdate: 'agent_message_chunk',
        messageId: 'lead-message',
        content: { type: 'text', text: 'reply' },
      },
    }),
    event(4, {
      kind: 'orchestration_update',
      session_id: root,
      update: {
        sessionUpdate: 'subagent_update',
        sessionId: middle,
        title: 'planner',
        state: { state: 'running' },
        parent_session_id: root,
        tier: 'middle',
        worker_name: 'planner',
        spawn_seq: 1,
        harness_id: 'lh',
        model_id: 'model-alpha',
        effort: 'medium',
      },
    }),
    event(5, {
      kind: 'orchestration_update',
      session_id: middle,
      update: {
        sessionUpdate: 'session_message',
        parent_session_id: root,
        senderSessionId: root,
        recipientSessionId: middle,
        content: [{ type: 'text', text: 'Coordinate the worker tree.' }],
      },
    }),
    event(6, {
      kind: 'orchestration_update',
      session_id: middle,
      update: {
        sessionUpdate: 'subagent_update',
        sessionId: worker,
        title: 'helper',
        state: { state: 'running' },
        parent_session_id: middle,
        tier: 'worker',
        worker_name: 'helper',
        spawn_seq: 2,
        harness_id: 'lh',
        model_id: 'model-alpha',
        effort: 'medium',
      },
    }),
    event(7, {
      kind: 'orchestration_update',
      session_id: worker,
      update: {
        sessionUpdate: 'session_message',
        parent_session_id: middle,
        senderSessionId: middle,
        recipientSessionId: worker,
        content: [{ type: 'text', text: 'Inspect the worker tree.' }],
      },
    }),
    event(8, {
      kind: 'orchestration_update',
      session_id: worker,
      update: {
        sessionUpdate: 'agent_message_chunk',
        messageId: 'worker-message',
        content: { type: 'text', text: 'worker hidden stream' },
      },
    }),
    event(9, {
      kind: 'orchestration_update',
      session_id: worker,
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'read-1',
        title: 'Read crew files',
        status: 'in_progress',
      },
    }),
    event(10, {
      kind: 'orchestration_update',
      session_id: worker,
      update: {
        sessionUpdate: 'usage_update',
        used: 40,
        size: 1000,
        cost: { amount: 0.2, currency: 'USD' },
        tier: 'worker',
        worker_name: 'helper',
        parent_session_id: middle,
        spawn_seq: 2,
      },
    }),
    event(11, {
      kind: 'orchestration_update',
      session_id: root,
      update: {
        sessionUpdate: 'usage_update',
        used: 100,
        size: 1000,
        cost: { amount: 0.3, currency: 'USD' },
        tier: 'lead',
      },
    }),
    event(12, {
      kind: 'permission_requested',
      card: {
        decision_id: decisionId,
        title: 'Run worker command',
        can_approve: true,
        can_deny: true,
        can_always_this_session: false,
        origin: 'Worker · helper',
      },
    }),
    event(13, {
      kind: 'orchestration_update',
      session_id: middle,
      update: {
        sessionUpdate: 'session_message',
        parent_session_id: middle,
        senderSessionId: worker,
        recipientSessionId: middle,
        content: [{ type: 'text', text: 'worker report complete' }],
      },
    }),
    event(14, {
      kind: 'orchestration_update',
      session_id: root,
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'lead-tool',
        title: 'Lead review',
        status: 'in_progress',
      },
    }),
  ]

  const emptyPaths = new Set([
    '/api/cloud/projects',
    '/api/cloud/chats',
    '/api/works',
    '/api/attention',
  ])
  const streamPaths = new Set([
    '/api/cloud/catalog/changes',
    '/api/live/changes',
    `/api/secret-chats/${secret.id}/stream`,
  ])
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (emptyPaths.has(url.pathname)) return route.fulfill({ json: [] })
    if (streamPaths.has(url.pathname))
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST')
      return route.fulfill({ json: { id: secret.id } })
    if (url.pathname === `/api/secret-chats/${secret.id}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({ json: events.filter((entry) => entry.seq > after) })
    }
    return route.fulfill({ status: 404 })
  })

  await page.goto('/')
  await page.getByText('More actions').click()
  await page.getByRole('button', { name: 'New Secret Chat' }).click()

  const transcript = page.getByRole('list', { name: 'Transcript' })
  await expect(transcript.getByText('Lead root reply')).toBeVisible()
  await expect(transcript.getByText('worker hidden stream')).toHaveCount(0)
  await expect(transcript.getByText('Read crew files')).toHaveCount(0)
  await expect(transcript.getByText('Lead review')).toBeVisible()

  const crew = page.getByRole('region', { name: 'Worker crew' })
  await expect(crew).toBeVisible()
  await expect(crew.locator('.crew-row').nth(0)).toContainText('planner')
  await expect(crew.locator('.crew-row').nth(1)).toContainText('helper')
  await expect(crew.locator('.crew-row').nth(1)).toContainText('approval required')
  await expect(crew.locator('.crew-row').nth(1).locator('.worker-anchor-glyph')).toHaveText('!')
  await expect(crew.locator('.crew-row').nth(1)).toContainText('ctx 40/1000')
  await expect(crew.locator('.crew-row').nth(1)).toContainText('0.2000 USD')
  await expect(crew).toContainText('1 needs attention')

  const usage = page.getByLabel('Session usage')
  await expect(usage).toContainText('ctx 100/1000')
  await expect(usage).toContainText('0.3000 USD')
  await expect(usage).not.toContainText('0.5000 USD')
  await usage.getByText('Usage by tier').click()
  await expect(usage.getByText('Worker · helper')).toBeVisible()
  await expect(usage.getByText('0.2000 USD')).toBeVisible()

  await expect(page.getByRole('region', { name: 'Pending decisions' })).toContainText(
    'Worker · helper',
  )

  await page.locator('.worker-anchor-button', { hasText: 'helper' }).first().click()
  const inspector = page.getByRole('dialog', { name: /Worker inspector helper/ })
  await expect(inspector).toBeVisible()
  await expect(
    inspector.getByRole('region', { name: 'Task' }).getByText('Inspect the worker tree.'),
  ).toBeVisible()
  await expect(inspector.getByText('worker hidden stream')).toBeVisible()
  await expect(
    inspector.getByRole('region', { name: 'Report' }).getByText('worker report complete'),
  ).toBeVisible()
  await expect(inspector.getByText('Read crew files')).toBeVisible()
  await expect(inspector.getByText(/model-alpha · medium/)).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(inspector).toHaveCount(0)
  await expect(page.locator('.worker-anchor-button', { hasText: 'helper' }).first()).toBeFocused()
  await page.locator('.worker-anchor-button', { hasText: 'helper' }).first().click()
  await expect(page.getByRole('dialog', { name: /Worker inspector helper/ })).toBeVisible()
  await page
    .getByRole('dialog', { name: /Worker inspector helper/ })
    .getByRole('button', { name: /← Back to parent · planner/ })
    .click()
  const parentInspector = page.getByRole('dialog', { name: /Worker inspector planner/ })
  await expect(parentInspector).toBeVisible()
  await expect(
    parentInspector.getByRole('region', { name: 'Task' }).getByText('Coordinate the worker tree.'),
  ).toBeVisible()
  await expect(parentInspector.getByRole('region', { name: 'Report' })).toHaveCount(0)
  await parentInspector.getByRole('button', { name: '← Back to parent · Lead' }).click()
  await expect(parentInspector).toHaveCount(0)

  const theme = page.getByLabel('Theme')
  await theme.selectOption('dark')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark')
  await expect
    .poll(() => page.evaluate(() => getComputedStyle(document.body).backgroundColor))
    .toBe('rgb(20, 27, 25)')
  await theme.selectOption('light')
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'light')
})

test('classifies terminal worker stop reasons and keeps failure details visible', async ({
  page,
}) => {
  const secret = { id: '7f51986f-3f7d-4d94-b474-1f6d8b3e4a11' }
  const root = secret.id
  const event = (seq: number, value: Record<string, unknown>) => ({
    logical_session_id: root,
    seq,
    ...value,
  })
  const subagent = (
    seq: number,
    id: string,
    name: string,
    spawnSeq: number,
    state: Record<string, unknown>,
    composition: Record<string, unknown> = {},
  ) =>
    event(seq, {
      kind: 'orchestration_update',
      session_id: root,
      update: {
        sessionUpdate: 'subagent_update',
        sessionId: id,
        title: name,
        state,
        parent_session_id: root,
        tier: 'worker',
        worker_name: name,
        spawn_seq: spawnSeq,
        ...composition,
      },
    })
  const message = (seq: number, scope: string, sender: string, recipient: string, text: string) =>
    event(seq, {
      kind: 'orchestration_update',
      session_id: scope,
      update: {
        sessionUpdate: 'session_message',
        parent_session_id: root,
        senderSessionId: sender,
        recipientSessionId: recipient,
        content: [{ type: 'text', text }],
      },
    })
  const initial = [
    event(1, { kind: 'prompt_submitted', text: 'Run worker status fixture.' }),
    subagent(2, 'alpha-worker', 'alpha', 1, { state: 'running' }),
    message(3, 'alpha-worker', root, 'alpha-worker', 'Inspect alpha.'),
    subagent(
      4,
      'beta-worker',
      'beta',
      2,
      { state: 'queued', limit: { harnessId: 'codex', modelId: null, maxConcurrent: 1 } },
      { harness_id: 'codex', model_id: 'provider/a-model-with-a-name-that-is-wider-than-a-phone' },
    ),
    subagent(5, 'gamma-worker', 'gamma', 3, { state: 'running' }),
    message(6, 'gamma-worker', root, 'gamma-worker', 'Inspect gamma.'),
  ]
  const followup = [
    event(7, {
      kind: 'orchestration_update',
      session_id: 'gamma-worker',
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'gamma-tool',
        title: 'Read gamma files',
        status: 'in_progress',
      },
    }),
    message(8, root, 'alpha-worker', root, 'alpha failure details'),
    subagent(9, 'alpha-worker', 'alpha', 1, { state: 'idle', stopReason: 'error' }),
    subagent(10, 'beta-worker', 'beta', 2, { state: 'idle', stopReason: 'cancelled' }),
    event(11, {
      kind: 'orchestration_update',
      session_id: 'gamma-worker',
      update: { sessionUpdate: 'tool_call_update', toolCallId: 'gamma-tool', status: 'completed' },
    }),
    subagent(12, 'gamma-worker', 'gamma', 3, { state: 'idle', stopReason: 'end_turn' }),
  ]
  let events = [...initial]
  let firstSecretStream = true
  let releaseStream: () => void = () => {}
  const streamReady = new Promise<void>((resolve) => {
    releaseStream = resolve
  })
  const frame = (entry: { seq: number }) =>
    `id: ${entry.seq}\nevent: session_event\ndata: ${JSON.stringify(entry)}\n\n`

  const emptyPaths = new Set([
    '/api/cloud/projects',
    '/api/cloud/chats',
    '/api/works',
    '/api/attention',
  ])
  const heartbeatPaths = new Set(['/api/cloud/catalog/changes', '/api/live/changes'])
  const fulfillFollowupStream = async (route: import('@playwright/test').Route) => {
    if (!firstSecretStream)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    firstSecretStream = false
    await streamReady
    return route.fulfill({
      contentType: 'text/event-stream',
      body: `retry: 60000\n${followup.map((entry) => frame(entry)).join('')}`,
    })
  }
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (emptyPaths.has(url.pathname)) return route.fulfill({ json: [] })
    if (heartbeatPaths.has(url.pathname))
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    if (url.pathname === `/api/secret-chats/${secret.id}/stream`)
      return fulfillFollowupStream(route)
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST')
      return route.fulfill({ json: { id: secret.id } })
    if (url.pathname === `/api/secret-chats/${secret.id}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({ json: events.filter((entry) => entry.seq > after) })
    }
    return route.fulfill({ status: 404 })
  })

  await page.goto('/')
  await page.getByText('More actions').click()
  await page.getByRole('button', { name: 'New Secret Chat' }).click()

  const crew = page.getByRole('region', { name: 'Worker crew' })
  await expect(crew).toBeVisible()
  await expect(crew.locator('.crew-row').nth(0)).toContainText('Running')
  const queued = crew.locator('.crew-row').nth(1)
  await expect(queued).toContainText('Queued')
  await expect(queued).toContainText('codex · 1 at once')
  await expect(queued.locator('.worker-elapsed')).toHaveText('')
  await expect(page.locator('.worker-anchor-button').nth(1)).toContainText('Queued')
  await page.setViewportSize({ width: 390, height: 844 })
  const status = await queued.getByText('Queued').boundingBox()
  expect((status?.x ?? 390) + (status?.width ?? 0)).toBeLessThan(390)
  await page.setViewportSize({ width: 1280, height: 720 })
  events = [...initial, ...followup]
  releaseStream()
  await expect(crew.locator('.crew-row').nth(0)).toContainText('alpha')
  await expect(crew.locator('.crew-row').nth(0)).toContainText('Failed')
  await expect(crew.locator('.crew-row').nth(1)).toContainText('beta')
  await expect(crew.locator('.crew-row').nth(1)).toContainText('Cancelled')
  await expect(crew.locator('.crew-row').nth(2)).toContainText('gamma')
  await expect(crew.locator('.crew-row').nth(2)).toContainText('Done')
  await expect(crew.locator('.crew-row').nth(2)).toContainText('Inspect gamma.')
  await expect(crew.locator('.crew-row').nth(2)).not.toContainText('Read gamma files')
  await expect(crew).toContainText('2 need attention')
  await expect(crew.locator('.crew-row').nth(0)).toContainText('alpha failure details')

  const anchors = page.locator('.worker-anchor-button')
  await expect(anchors.nth(0)).toContainText('alpha')
  await expect(anchors.nth(1)).toContainText('beta')
  await anchors.first().click()
  const inspector = page.getByRole('dialog', { name: /Worker inspector alpha/ })
  await expect(inspector).toContainText('Failed')
  await expect(inspector.getByRole('region', { name: 'Report' })).toContainText(
    'alpha failure details',
  )
  await inspector.getByRole('button', { name: 'Close worker inspector' }).click()
  await anchors.nth(2).click()
  await expect(page.getByRole('dialog', { name: /Worker inspector gamma/ })).toContainText(
    'Read gamma files',
  )
})

test('clears a stale root cost only on an explicit null without double-counting workers', async ({
  page,
}) => {
  const secret = { id: '8f51986f-3f7d-4d94-b474-1f6d8b3e4a11' }
  const root = secret.id
  const event = (seq: number, value: Record<string, unknown>) => ({
    logical_session_id: root,
    seq,
    ...value,
  })
  const usage = (seq: number, scope: string, cost: unknown, extra: Record<string, unknown> = {}) =>
    event(seq, {
      kind: 'orchestration_update',
      session_id: scope,
      update: { sessionUpdate: 'usage_update', used: 100 + seq, size: 1000, cost, ...extra },
    })
  const events = [
    event(1, { kind: 'prompt_submitted', text: 'Check usage rollup.' }),
    usage(2, root, { amount: 0.3, currency: 'USD' }, { tier: 'lead' }),
    usage(
      3,
      'middle-worker',
      { amount: 0.1, currency: 'USD' },
      { tier: 'middle', worker_name: 'planner', spawn_seq: 1 },
    ),
    usage(
      4,
      'leaf-worker',
      { amount: 0.2, currency: 'USD' },
      { tier: 'worker', worker_name: 'helper', spawn_seq: 2 },
    ),
    usage(5, root, null, { tier: 'lead' }),
  ]

  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (
      url.pathname === '/api/cloud/projects' ||
      url.pathname === '/api/cloud/chats' ||
      url.pathname === '/api/works' ||
      url.pathname === '/api/attention'
    )
      return route.fulfill({ json: [] })
    if (
      url.pathname === '/api/cloud/catalog/changes' ||
      url.pathname === '/api/live/changes' ||
      url.pathname === `/api/secret-chats/${secret.id}/stream`
    ) {
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    }
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST')
      return route.fulfill({ json: { id: secret.id } })
    if (url.pathname === `/api/secret-chats/${secret.id}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({ json: events.filter((entry) => entry.seq > after) })
    }
    return route.fulfill({ status: 404 })
  })

  await page.goto('/')
  await page.getByText('More actions').click()
  await page.getByRole('button', { name: 'New Secret Chat' }).click()

  const usageBadge = page.getByLabel('Session usage')
  await expect(usageBadge).toContainText('ctx 105/1000')
  await expect(usageBadge).not.toContainText('0.3000 USD')
  await expect(usageBadge).not.toContainText('0.6000 USD')
  await usageBadge.getByText('Usage by tier').click()
  await expect(usageBadge.getByText('Middle · planner')).toBeVisible()
  await expect(usageBadge.getByText('0.1000 USD')).toBeVisible()
  await expect(usageBadge.getByText('Worker · helper')).toBeVisible()
  await expect(usageBadge.getByText('0.2000 USD')).toBeVisible()
})
