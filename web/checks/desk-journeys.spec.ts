import { expect, test } from '@playwright/test'

function baseEvent(id: string, seq: number, value: Record<string, unknown>) {
  return { logical_session_id: id, seq, ...value }
}

function answer(text: string) {
  return {
    kind: 'agent_update',
    update: {
      sessionUpdate: 'agent_message',
      messageId: `m-${text}`,
      content: [{ type: 'text', text }],
    },
  }
}

async function installBaseRoutes(
  page: import('@playwright/test').Page,
  extra: (
    url: URL,
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => Promise<boolean>,
) {
  const emptyListPaths = new Set(['/api/works', '/api/attention'])
  await page.route('**/api/**', async (route) => {
    const request = route.request()
    const url = new URL(request.url())
    if ((await extra(url, route, request)) !== false) return
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (
      request.method() === 'GET' &&
      (url.pathname === '/api/cloud/projects' || url.pathname === '/api/cloud/chats')
    )
      return route.fulfill({ json: [] })
    if (emptyListPaths.has(url.pathname)) return route.fulfill({ json: [] })
    if (url.pathname === '/api/cloud/catalog/changes' || url.pathname === '/api/live/changes') {
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    }
    return route.fulfill({ status: 404, body: 'not found' })
  })
}

test('new saved chat preserves drafts and reuses one created chat across send retry', async ({
  page,
}) => {
  const chatId = '11111111-1111-4111-8111-111111111111'
  const createdChats = new Map<string, string>()
  const promptBodies: Array<Record<string, unknown>> = []
  let failFirstCreate = true
  let failFirst = true
  const batch = [
    baseEvent(chatId, 1, {
      kind: 'prompt_submitted',
      text: 'Write the launch note.',
      turn_id: 'turn-1',
    }),
    baseEvent(chatId, 2, { ...answer('Launch note saved.'), turn_id: 'turn-1' }),
    baseEvent(chatId, 3, { kind: 'prompt_finished', turn_id: 'turn-1' }),
  ]
  const createCloudChat = (
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    const body = request.postDataJSON()
    expect(body.title).toBe('Write the launch note.')
    expect(body.id).toMatch(/^[0-9a-f-]{36}$/)
    if (!createdChats.has(body.id)) {
      createdChats.set(body.id, chatId)
      if (failFirstCreate) {
        failFirstCreate = false
        return route.fulfill({ status: 500, body: 'created but response lost' })
      }
    }
    return route.fulfill({ status: 201, json: { id: chatId } })
  }
  await installBaseRoutes(page, async (url, route, request) => {
    if (url.pathname === '/api/cloud/chats' && request.method() === 'POST')
      return createCloudChat(route, request).then(() => true)
    if (url.pathname === `/api/cloud/chats/${chatId}/prompts` && request.method() === 'POST') {
      promptBodies.push(request.postDataJSON())
      if (failFirst) {
        failFirst = false
        await route.fulfill({ status: 500, body: 'fixture failure' })
      } else {
        await route.fulfill({ json: batch })
      }
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      await route.fulfill({ json: batch.filter((event) => event.seq > after) })
      return true
    }
    if (
      url.pathname === `/api/cloud/chats/${chatId}/stream` ||
      url.pathname === `/api/cloud/chats/${chatId}/preview`
    ) {
      await route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
      return true
    }
    return false
  })

  await page.goto('/')
  await page.getByLabel('Message').fill('Write the launch note.')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(
    page.getByText(/outcome is uncertain|Send failed|Could not create or send/),
  ).toBeVisible()
  await expect(page.getByLabel('Message')).toHaveValue('Write the launch note.')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(
    page.getByText(/outcome is uncertain|first turn failed|Could not create or send/),
  ).toBeVisible()
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(page.getByText('Launch note saved.')).toBeVisible()
  expect(createdChats.size).toBe(1)
  expect(promptBodies).toHaveLength(2)
  expect(promptBodies[0].request_id).toBe(promptBodies[1].request_id)
  await expect(page.getByLabel('Message')).toHaveValue('')
})

test('cross-session attention revalidates and opens the pending typed decision', async ({
  page,
}) => {
  const secretId = '22222222-2222-4222-8222-222222222222'
  const decisionId = '33333333-3333-4333-8333-333333333333'
  const requested = baseEvent(secretId, 1, {
    kind: 'permission_requested',
    card: {
      decision_id: decisionId,
      title: 'Review the exact request',
      can_approve: true,
      can_deny: true,
      can_always_this_session: false,
    },
  })
  let attentionReads = 0
  await installBaseRoutes(page, async (url, route, request) => {
    if (url.pathname === '/api/attention') {
      attentionReads += 1
      await route.fulfill({
        json: [{ kind: 'secret', id: secretId, decision_id: decisionId, type: 'permission' }],
      })
      return true
    }
    if (url.pathname === `/api/secret-chats/${secretId}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      await route.fulfill({ json: after === 0 ? [requested] : [] })
      return true
    }
    if (url.pathname === `/api/secret-chats/${secretId}/stream`) {
      await route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
      return true
    }
    if (
      url.pathname === `/api/secret-chats/${secretId}/permissions/${decisionId}` &&
      request.method() === 'POST'
    ) {
      expect(request.postDataJSON()).toEqual({ decision: 'deny' })
      await route.fulfill({ json: { status: 'resolved' } })
      return true
    }
    return false
  })

  await page.goto('/')
  await expect.poll(() => attentionReads).toBeGreaterThan(0)
  await page.getByRole('button', { name: /Needs attention 1/ }).click()
  const dock = page.getByRole('region', { name: 'Pending decisions' })
  await expect(dock).toBeVisible()
  await expect(dock.getByRole('heading', { name: 'Review the exact request' })).toBeVisible()
  await expect(dock.getByText(/Secret chat/)).toBeVisible()
  await dock.getByRole('button', { name: 'Deny' }).click()
  await expect(dock.getByRole('button', { name: 'Deny' })).toBeDisabled()
})

test('multiple attention entries open a chooser and revalidate the chosen request', async ({
  page,
}) => {
  const secretId = '22222222-2222-4222-8222-222222222223'
  const cloudId = '22222222-2222-4222-8222-222222222224'
  const decisionId = '33333333-3333-4333-8333-333333333334'
  const requested = baseEvent(secretId, 1, {
    kind: 'permission_requested',
    card: {
      decision_id: decisionId,
      title: 'Chosen secret request',
      can_approve: true,
      can_deny: true,
      can_always_this_session: false,
    },
  })
  await installBaseRoutes(page, async (url, route) => {
    if (url.pathname === '/api/cloud/chats' && route.request().method() === 'GET') {
      await route.fulfill({
        json: [{ id: cloudId, title: 'Reachable saved title', project_id: null, created_at_ms: 1 }],
      })
      return true
    }
    if (url.pathname === '/api/attention') {
      await route.fulfill({
        json: [
          {
            kind: 'cloud',
            id: cloudId,
            decision_id: 'cccccccc-cccc-4ccc-8ccc-cccccccccccc',
            type: 'permission',
          },
          { kind: 'secret', id: secretId, decision_id: decisionId, type: 'permission' },
        ],
      })
      return true
    }
    if (url.pathname === `/api/secret-chats/${secretId}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      await route.fulfill({ json: [requested].filter((event) => event.seq > after) })
      return true
    }
    if (url.pathname === `/api/secret-chats/${secretId}/stream`) {
      await route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
      return true
    }
    return false
  })

  await page.goto('/')
  await page.getByRole('button', { name: /Needs attention 2/ }).click()
  const chooser = page.getByRole('region', { name: 'Pending requests' })
  await expect(chooser).toBeVisible()
  await expect(chooser.getByText('Reachable saved title · cloud · permission')).toBeVisible()
  await chooser.getByText(/Secret chat · secret · permission/).click()
  const dock = page.getByRole('region', { name: 'Pending decisions' })
  await expect(dock.getByRole('heading', { name: 'Chosen secret request' })).toBeVisible()
})

test('cloud send reconciles a saved attempt after an uncertain HTTP failure without replaying it', async ({
  page,
}) => {
  const chatId = '44444444-4444-4444-8444-444444444444'
  const requestId = '55555555-5555-4555-8555-555555555555'
  const batch = [
    baseEvent(chatId, 1, {
      kind: 'prompt_submitted',
      text: 'Confirm reconciliation.',
      turn_id: 'turn-reconciled',
    }),
    baseEvent(chatId, 2, { ...answer('Exactly one saved reply.'), turn_id: 'turn-reconciled' }),
    baseEvent(chatId, 3, { kind: 'prompt_finished', turn_id: 'turn-reconciled' }),
  ]
  let posts = 0
  let attemptReads = 0
  const fulfillAttempt = async (url: URL, route: import('@playwright/test').Route) => {
    attemptReads += 1
    expect(url.searchParams.get('request_id')).not.toBe(requestId)
    const status =
      attemptReads === 1
        ? {
            status: 'generating',
            request_id: url.searchParams.get('request_id'),
            text: 'Partial unsaved',
          }
        : {
            status: 'saved',
            request_id: url.searchParams.get('request_id'),
            turn_id: 'turn-reconciled',
            head: 3,
          }
    await route.fulfill({ json: status })
  }
  const streamPaths = new Set([
    `/api/cloud/chats/${chatId}/stream`,
    `/api/cloud/chats/${chatId}/preview`,
  ])
  const handleReconciliationRoute = async (
    url: URL,
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    if (url.pathname === '/api/cloud/chats' && request.method() === 'GET') {
      await route.fulfill({
        json: [{ id: chatId, title: 'Reconciliation chat', project_id: null, created_at_ms: 1 }],
      })
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      await route.fulfill({ json: posts === 0 ? [] : batch.filter((event) => event.seq > after) })
      return true
    }
    if (streamPaths.has(url.pathname)) {
      await route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/prompts` && request.method() === 'POST') {
      posts += 1
      expect(request.postDataJSON().request_id).toMatch(/^[0-9a-f-]{36}$/)
      await route.fulfill({ status: 500, body: 'lost response' })
      return true
    }
    return false
  }
  await installBaseRoutes(page, async (url, route, request) => {
    if (await handleReconciliationRoute(url, route, request)) return true
    if (url.pathname === `/api/cloud/chats/${chatId}/attempt`) {
      await fulfillAttempt(url, route)
      return true
    }
    return false
  })

  await page.goto('/')
  await page.getByRole('button', { name: 'Reconciliation chat' }).click()
  await page.getByLabel('Message').fill('Confirm reconciliation.')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(page.getByText('Exactly one saved reply.')).toBeVisible({ timeout: 8000 })
  await expect(page.getByText('Exactly one saved reply.')).toHaveCount(1)
  expect(posts).toBe(1)
  expect(attemptReads).toBeGreaterThan(0)
})

test('catalog expands project pages and fetches older keyset pages without draining everything', async ({
  page,
}) => {
  const project = {
    id: '66666666-6666-4666-8666-666666666666',
    title: 'Paged project',
    instructions: '',
    created_at_ms: 100,
  }
  const firstPage = Array.from({ length: 50 }, (_, index) => ({
    id: `70000000-0000-4000-8000-${String(index).padStart(12, '0')}`,
    title: `Visible chat ${index}`,
    project_id: null,
    created_at_ms: 200 - index,
  }))
  const projectChat = {
    id: '77777777-7777-4777-8777-777777777777',
    title: 'Project-only chat',
    project_id: project.id,
    created_at_ms: 99,
  }
  const projectPage = [
    project,
    ...Array.from({ length: 49 }, (_, index) => ({
      id: `55555555-0000-4000-8000-${String(index).padStart(12, '0')}`,
      title: `Older project ${index}`,
      instructions: '',
      created_at_ms: 99 - index,
    })),
  ]
  const projectReads: string[] = []
  const beforeValues: Array<string | null> = []
  const projectBeforeValues: Array<string | null> = []
  const fulfillPagedChats = async (url: URL, route: import('@playwright/test').Route) => {
    beforeValues.push(url.searchParams.get('before'))
    if (url.searchParams.get('project_id') === project.id) {
      projectReads.push(url.search)
      await route.fulfill({ json: [projectChat] })
      return
    }
    await route.fulfill({ json: url.searchParams.has('before') ? [] : firstPage })
  }
  await installBaseRoutes(page, async (url, route, request) => {
    if (url.pathname === '/api/cloud/projects' && request.method() === 'GET') {
      projectBeforeValues.push(url.searchParams.get('before'))
      await route.fulfill({ json: url.searchParams.has('before') ? [] : projectPage })
      return true
    }
    if (url.pathname === '/api/cloud/chats' && request.method() === 'GET') {
      await fulfillPagedChats(url, route)
      return true
    }
    return false
  })

  await page.goto('/')
  await page
    .locator('.nav-group', { hasText: 'Paged project' })
    .first()
    .getByRole('button', { name: 'Chats', exact: true })
    .click()
  await expect(page.getByRole('button', { name: 'Project-only chat' })).toBeVisible()
  expect(projectReads.some((query) => query.includes(`project_id=${project.id}`))).toBe(true)
  const requestsBeforeOlder = beforeValues.length
  await page.getByRole('button', { name: 'Load older chats' }).click()
  await expect.poll(() => beforeValues.length).toBe(requestsBeforeOlder + 1)
  expect(beforeValues.at(-1)).toMatch(/^151:/)
  const projectReadsBeforeOlder = projectBeforeValues.length
  await page.getByRole('button', { name: 'Load older projects' }).click()
  await expect.poll(() => projectBeforeValues.length).toBe(projectReadsBeforeOlder + 1)
  expect(projectBeforeValues.at(-1)).toMatch(/^51:/)
})

test('mobile composer keeps multiline editing and sends with Enter while preserving reading geometry', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await installBaseRoutes(page, async () => false)
  await page.goto('/')
  const composer = page.getByLabel('Message')
  await composer.click()
  await composer.fill('first line')
  await composer.press('Shift+Enter')
  await composer.pressSequentially('second line')
  await expect(composer).toHaveValue('first line\nsecond line')
  const before = await page.evaluate(() => ({
    overflow: document.documentElement.scrollWidth > window.innerWidth,
    reading: document.querySelector('.new-chat-spacer')?.getBoundingClientRect().height ?? 0,
    viewport: window.innerHeight,
  }))
  expect(before.overflow).toBe(false)
  expect(before.reading / before.viewport).toBeGreaterThan(0.3)
  await composer.press('Enter')
  await expect(page.getByText(/Could not create or send|outcome is uncertain/)).toBeVisible()
  await expect(composer).toHaveValue('first line\nsecond line')

  await page.setViewportSize({ width: 320, height: 640 })
  await expect(composer).toBeVisible()
  await expect(page.getByRole('button', { name: 'Send', exact: true })).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth)).toBe(
    false,
  )
  await page.setViewportSize({ width: 390, height: 500 })
  const keyboardGeometry = await page.evaluate(() => {
    const send = Array.from(document.querySelectorAll('button'))
      .find((button) => button.textContent === 'Send')
      ?.getBoundingClientRect()
    const area = document.querySelector('.composer')?.getBoundingClientRect()
    return {
      sendVisible: send !== undefined && send.bottom <= window.innerHeight && send.top >= 0,
      composerVisible: area !== undefined && area.bottom <= window.innerHeight + 1,
      overflow: document.documentElement.scrollWidth > window.innerWidth,
    }
  })
  expect(keyboardGeometry).toEqual({ sendVisible: true, composerVisible: true, overflow: false })
})

test('initial long saved history anchors at the latest answer without mobile chrome overlap', async ({
  page,
}) => {
  const chatId = 'abababab-abab-4bab-8bab-abababababab'
  const events = Array.from({ length: 12 }, (_, index) => {
    const turn = index + 1
    const base = index * 3 + 1
    return [
      baseEvent(chatId, base, {
        kind: 'prompt_submitted',
        text: `Question ${turn} with enough text to make the reading column grow`,
        turn_id: `turn-${turn}`,
      }),
      baseEvent(chatId, base + 1, {
        ...answer(`Answer ${turn} ${'latest sample '.repeat(8)}`),
        turn_id: `turn-${turn}`,
      }),
      baseEvent(chatId, base + 2, { kind: 'prompt_finished', turn_id: `turn-${turn}` }),
    ]
  }).flat()
  await installBaseRoutes(page, async (url, route) => {
    if (url.pathname === '/api/cloud/chats' && route.request().method() === 'GET') {
      await route.fulfill({
        json: [
          {
            id: chatId,
            title: 'Twelve turn chat with a very long title',
            project_id: null,
            created_at_ms: 1,
          },
        ],
      })
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/history`) {
      await route.fulfill({
        json: {
          version: 1,
          logical_session_id: chatId,
          head: 36,
          floor: 2,
          before: null,
          state: [
            baseEvent(chatId, 2, {
              kind: 'agent_update',
              update: {
                sessionUpdate: 'agent_message',
                messageId: 'overlap',
                content: [{ type: 'text', text: 'stale overlapping prefix' }],
              },
            }),
          ],
          events: events.filter((event) => event.seq >= 2),
        },
      })
      return true
    }
    if (
      url.pathname === `/api/cloud/chats/${chatId}/stream` ||
      url.pathname === `/api/cloud/chats/${chatId}/preview`
    ) {
      await route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
      return true
    }
    return false
  })

  for (const width of [390, 320]) {
    await page.setViewportSize({ width, height: width === 390 ? 844 : 640 })
    await page.goto('/')
    await page.locator('.nav-toggle').dispatchEvent('click')
    await expect(page.getByRole('navigation', { name: 'Conversations' })).toBeVisible()
    await page.getByRole('button', { name: /Twelve turn chat/ }).click()
    const lastAnswer = page.getByText(/Answer 12/).last()
    await expect(lastAnswer).toBeVisible()
    const geometry = await page.evaluate(() => {
      const pane = document.querySelector('.transcript-scroll')?.getBoundingClientRect()
      const answer = Array.from(document.querySelectorAll('.desk-row-agent'))
        .at(-1)
        ?.getBoundingClientRect()
      const menu = document.querySelector('.nav-toggle')?.getBoundingClientRect()
      const title = document.querySelector('.desk-toolbar h1')?.getBoundingClientRect()
      return { pane, answer, menu, title }
    })
    const { pane, answer, menu, title } = geometry
    expect(pane).toBeTruthy()
    expect(answer).toBeTruthy()
    expect(menu).toBeTruthy()
    expect(title).toBeTruthy()
    if (!pane || !answer || !menu || !title) throw new Error('missing layout geometry')
    expect(answer.top).toBeGreaterThanOrEqual(pane.top - 1)
    expect(answer.bottom).toBeLessThanOrEqual(pane.bottom + 1)
    expect(menu.right).toBeLessThanOrEqual(title.left)
    await expect(page.getByText('stale overlapping prefix')).toHaveCount(0)
  }
})

test('saved history slides the older display window and keeps loading older pages', async ({
  page,
}) => {
  const chatId = '88888888-8888-4888-8888-888888888888'
  const beforeReads: Array<string | null> = []
  const pageFor = (floor: number, head: number, before: number | null) => ({
    version: 1,
    logical_session_id: chatId,
    head,
    floor,
    before,
    state: [] as Array<Record<string, unknown>>,
    events: Array.from({ length: head - floor + 1 }, (_, index) =>
      baseEvent(chatId, floor + index, { kind: 'prompt_finished' }),
    ),
  })
  await installBaseRoutes(page, async (url, route) => {
    if (url.pathname === '/api/cloud/chats' && route.request().method() === 'GET') {
      await route.fulfill({
        json: [{ id: chatId, title: 'Long saved chat', project_id: null, created_at_ms: 1 }],
      })
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/history`) {
      const before = url.searchParams.get('before')
      beforeReads.push(before)
      if (before === null) {
        await route.fulfill({ json: pageFor(97, 100, null) })
        return true
      }
      const end = Number(before) - 1
      const floor = end - 3
      const page = pageFor(floor, end, Number(before))
      page.state = [
        ...(floor === 93
          ? [
              baseEvent(chatId, floor - 2, {
                kind: 'agent_update',
                update: { sessionUpdate: 'usage_update', used: 999999, size: 999999 },
              }),
              baseEvent(chatId, floor - 1, {
                kind: 'permission_requested',
                card: {
                  decision_id: '99999999-9999-4999-8999-999999999999',
                  title: 'Expired older approval',
                  can_approve: true,
                  can_deny: true,
                },
              }),
            ]
          : []),
        baseEvent(chatId, floor, {
          kind: 'agent_update',
          update: {
            sessionUpdate: 'agent_message',
            messageId: `overlap-${floor}`,
            content: [{ type: 'text', text: 'overlapping older prefix' }],
          },
        }),
      ]
      await route.fulfill({ json: page })
      return true
    }
    if (
      url.pathname === `/api/cloud/chats/${chatId}/stream` ||
      url.pathname === `/api/cloud/chats/${chatId}/preview`
    ) {
      await route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
      return true
    }
    return false
  })

  await page.goto('/')
  await page.getByRole('button', { name: 'Long saved chat' }).click()
  await expect.poll(() => beforeReads.length).toBe(1)
  expect(beforeReads[0]).toBeNull()
  for (let round = 0; round < 4; round += 1) {
    await page.getByRole('button', { name: 'Load older history' }).click()
    await expect.poll(() => beforeReads.length).toBe(round + 2)
  }
  expect(beforeReads.slice(1)).toEqual(['97', '93', '89', '85'])
  await expect(page.getByRole('button', { name: 'Return to latest' })).toBeVisible()
  await page.getByRole('button', { name: 'Load older history' }).click()
  await expect.poll(() => beforeReads.length).toBe(6)
  expect(beforeReads.at(-1)).toBe('81')
  await page.getByRole('button', { name: 'Return to latest' }).click()
  await expect(page.getByRole('button', { name: 'Load older history' })).toBeVisible()
  await expect(page.getByText('overlapping older prefix')).toHaveCount(0)
  await expect(page.getByText('Expired older approval')).toHaveCount(0)
  await expect(page.getByText(/ctx 999999/)).toHaveCount(0)
})

test('saved chat target switch validates catalog choice and preserves the old target on failure', async ({
  page,
}) => {
  const chatId = '99999999-9999-4999-8999-999999999999'
  const catalog = {
    targets: [
      { harness: 'alpha', models: ['alpha-fast', 'alpha-deep'], default_model: 'alpha-fast' },
      { harness: 'beta', models: ['beta-deep'], default_model: 'beta-deep' },
    ],
  }
  let effective = { harness: 'beta', model: 'beta-deep', source: 'project' }
  const switches: Array<Record<string, unknown>> = []
  let failFirstSwitch = true
  const handleSwitch = async (
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    switches.push(request.postDataJSON())
    if (failFirstSwitch) {
      failFirstSwitch = false
      await route.fulfill({ status: 409, body: 'target unavailable' })
      return
    }
    effective = { harness: 'alpha', model: 'alpha-deep', source: 'chat' }
    await route.fulfill({ json: [] })
  }
  await installBaseRoutes(page, async (url, route, request) => {
    if (url.pathname === '/api/cloud/chats' && request.method() === 'GET') {
      await route.fulfill({
        json: [{ id: chatId, title: 'Targeted chat', project_id: null, created_at_ms: 1 }],
      })
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/targets`) {
      await route.fulfill({ json: { ...catalog, ...effective } })
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/switch` && request.method() === 'POST') {
      await handleSwitch(route, request)
      return true
    }
    if (url.pathname === `/api/cloud/chats/${chatId}/events`) {
      await route.fulfill({ json: [] })
      return true
    }
    if (
      url.pathname === `/api/cloud/chats/${chatId}/stream` ||
      url.pathname === `/api/cloud/chats/${chatId}/preview`
    ) {
      await route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
      return true
    }
    return false
  })

  await page.goto('/')
  await page.getByRole('button', { name: 'Targeted chat' }).click()
  await page.locator('.desk-more summary').click()
  await page.getByRole('button', { name: /Model:/ }).click()
  const popover = page.locator('.target-popover')
  await expect(popover).toContainText('Effective beta / beta-deep · project default')
  await popover.getByLabel('Search harnesses').fill('alph')
  await popover.getByLabel('Harness', { exact: true }).selectOption('alpha')
  await popover.getByLabel('Search models').fill('deep')
  await popover.getByRole('button', { name: 'alpha-deep' }).click()
  await expect(popover).toContainText('Pending selection: alpha / alpha-deep')
  await popover.getByRole('button', { name: 'Review target switch' }).click()
  await popover.getByRole('button', { name: 'Confirm switch' }).click()
  await expect(
    page.getByText(
      /previous target remains selected|requested target is unavailable|Could not switch/,
    ),
  ).toBeVisible()
  await expect(popover.getByLabel('Harness', { exact: true })).toHaveValue('beta')

  await popover.getByLabel('Search harnesses').fill('alph')
  await popover.getByLabel('Harness', { exact: true }).selectOption('alpha')
  await popover.getByLabel('Search models').fill('deep')
  await popover.getByRole('button', { name: 'alpha-deep' }).click()
  await popover.getByRole('button', { name: 'Review target switch' }).click()
  await popover.getByRole('button', { name: 'Confirm switch' }).click()
  await expect(page.getByText('Saved chat target switched to alpha / alpha-deep.')).toBeVisible()
  expect(switches).toEqual([
    { harness: 'alpha', model: 'alpha-deep' },
    { harness: 'alpha', model: 'alpha-deep' },
  ])
  await page.getByRole('button', { name: /Model:/ }).click()
  await expect(page.locator('.target-popover')).toContainText(
    'Effective alpha / alpha-deep · chat preference',
  )
})
