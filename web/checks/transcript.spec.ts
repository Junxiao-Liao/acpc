import { expect, test } from '@playwright/test'

test('projects activity cards and corrected messages in a secret chat transcript', async ({
  page,
}) => {
  const secret = { id: 'f51986f3-5f7d-4d94-b474-1f6d8b3e4a11' }
  const chat = {
    id: '3dce6441-f26e-49ec-a4f2-a492ef971ced',
    title: 'Fixture cloud chat',
    project_id: null,
    created_at_ms: 1,
  }
  const event = (seq: number, value: Record<string, unknown>) => ({
    logical_session_id: secret.id,
    seq,
    ...value,
  })
  const initial = [
    event(1, { kind: 'prompt_submitted', text: 'Inspect the branch.' }),
    event(2, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'agent_message_chunk',
        messageId: 'A',
        content: { type: 'text', text: 'Provisional reply' },
      },
    }),
    event(3, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'X',
        title: '<img src=/unexpected>',
        name: 'Lookup',
        status: 'in_progress',
        rawInput: { sentinel: 'rawInput-sentinel-value' },
      },
    }),
    event(4, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'subagent_update',
        sessionId: 'branch',
        title: 'Scout',
        state: { state: 'running' },
      },
    }),
  ]
  const followup = [
    event(5, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'tool_call_update',
        toolCallId: 'X',
        status: 'completed',
        rawOutput: { sentinel: 'rawOutput-sentinel-value' },
      },
    }),
    event(6, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'subagent_update',
        sessionId: 'branch',
        state: { state: 'idle', stopReason: 'cancelled' },
      },
    }),
    event(7, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'agent_message',
        messageId: 'A',
        content: [
          { type: 'text', text: 'Corrected' },
          { type: 'resource', text: 'non-text-sentinel-value' },
        ],
      },
    }),
    event(8, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'agent_message_chunk',
        messageId: 'A',
        content: { type: 'text', text: ' reply' },
      },
    }),
    event(9, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'agent_message',
        messageId: 'B',
        content: { type: 'text', text: 'Separate reply' },
      },
    }),
    event(10, { kind: 'prompt_finished' }),
    event(11, {
      kind: 'agent_update',
      update: {
        sessionUpdate: 'agent_message',
        messageId: 'A',
        content: [{ type: 'text', text: 'Corrected reply (final)' }],
      },
    }),
  ]
  let events = [...initial]
  let releaseStream: () => void = () => {}
  const streamReady = new Promise<void>((resolve) => {
    releaseStream = resolve
  })
  const frame = (entry: { seq: number }) =>
    `id: ${entry.seq}\nevent: session_event\ndata: ${JSON.stringify(entry)}\n\n`
  let firstSecretStream = true
  const staticJson = new Map<string, unknown>([
    ['/api/auth/session', { email: 'reader@example.test' }],
    ['/api/cloud/projects', []],
    ['/api/cloud/chats', [chat]],
    [`/api/cloud/chats/${chat.id}/events`, []],
  ])
  const fulfillSecretStream = async (url: URL, route: import('@playwright/test').Route) => {
    if (!firstSecretStream)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    firstSecretStream = false
    await streamReady
    const after = Number(url.searchParams.get('after_seq') ?? 0)
    const body = `retry: 60000\n${events
      .filter((entry) => entry.seq > after && entry.seq <= 10)
      .map((entry) => frame(entry))
      .join('')}`
    return route.fulfill({ contentType: 'text/event-stream', body })
  }
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (staticJson.has(url.pathname)) return route.fulfill({ json: staticJson.get(url.pathname) })
    if (url.pathname === `/api/cloud/chats/${chat.id}/stream`)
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
    if (url.pathname === `/api/secret-chats/${secret.id}/stream`)
      return fulfillSecretStream(url, route)
    return route.fulfill({ status: 404 })
  })

  try {
    await page.goto('/')
    await page.getByText('More actions').click()
    await page.getByRole('button', { name: 'New Secret Chat' }).click()
    const transcript = page.getByRole('list', { name: 'Transcript' })
    await expect(transcript.getByText('Provisional reply')).toBeVisible()
    const cards = transcript.locator('.transcript-activity')
    await expect(cards).toHaveCount(2)
    const toolCard = cards.nth(0)
    const workerCard = cards.nth(1)
    await expect(toolCard).toContainText('<img src=/unexpected>')
    await expect(toolCard.locator('.activity-status')).toHaveText('Running')
    await expect(workerCard).toContainText('Scout')
    await expect(workerCard.locator('.activity-status')).toHaveText('Running')
    await expect(transcript.locator('img')).toHaveCount(0)
    await expect(transcript.locator('a')).toHaveCount(0)
    await expect(transcript.getByText('rawInput-sentinel-value')).toHaveCount(0)

    events = [...initial, ...followup]
    releaseStream()
    await expect(transcript.getByText('Corrected reply', { exact: true })).toBeVisible()
    await expect(transcript.getByText('Separate reply')).toBeVisible()
    await expect(transcript.getByText('Provisional reply')).toHaveCount(0)
    await expect(toolCard.locator('.activity-status')).toHaveText('Completed')
    await expect(toolCard).toContainText('<img src=/unexpected>')
    await expect(workerCard.locator('.activity-status')).toHaveText('Cancelled')
    await expect(workerCard).toContainText('Scout')
    await expect(cards).toHaveCount(2)
    await expect(transcript.getByText('rawOutput-sentinel-value')).toHaveCount(0)
    await expect(transcript.getByText('non-text-sentinel-value')).toHaveCount(0)

    await page.setViewportSize({ width: 390, height: 844 })
    const overflow = await page.evaluate(
      () => document.documentElement.scrollWidth > window.innerWidth,
    )
    expect(overflow).toBe(false)

    await page.getByRole('button', { name: 'Fixture cloud chat' }).click()
    const emptyTranscript = page.getByRole('list', { name: 'Transcript' })
    await expect(emptyTranscript).toHaveCount(1)
    await expect(
      emptyTranscript.getByText('No notes yet. Start the conversation below.'),
    ).toBeVisible()
    await page.getByRole('button', { name: 'Conversations' }).click()
    await page.getByRole('button', { name: 'Secret chat', exact: true }).click()
    const revisited = page.getByRole('list', { name: 'Transcript' })
    await expect(revisited.getByText('Corrected reply (final)', { exact: true })).toBeVisible()
    await expect(revisited.getByText('Corrected reply', { exact: true })).toHaveCount(0)
    await expect(revisited.getByText('Separate reply')).toBeVisible()
    const revisitedCards = revisited.locator('.transcript-activity')
    await expect(revisitedCards).toHaveCount(2)
    await expect(revisitedCards.nth(0).locator('.activity-status')).toHaveText('Completed')
    await expect(revisitedCards.nth(1).locator('.activity-status')).toHaveText('Cancelled')
  } finally {
    releaseStream()
  }
})
