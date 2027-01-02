import { expect } from '@playwright/test'
import { openTemporaryChat } from './support/actions'
import { test } from './support/test'

test('secret chat shows queued prompts and stops the active reply', async ({ page }) => {
  const secret = { id: '7b2e0c3f-3c21-4e9f-9a56-2e6f1c5a8b44' }
  const chat = {
    id: '3dce6441-f26e-49ec-a4f2-a492ef971ced',
    title: 'Fixture cloud chat',
    project_id: null,
    created_at_ms: 1,
  }
  const turnA = 'aa11b2c3-1111-4a11-9a11-aa1111111111'
  const turnB = 'bb22c3d4-2222-4b22-8b22-bb2222222222'
  const steeredSource = 'cc33d4e5-3333-4c33-9c33-cc3333333333'
  const event = (seq: number, kind: string, turn: string) => ({
    logical_session_id: secret.id,
    seq,
    kind,
    turn_id: turn,
  })
  const steeredSubmission = {
    logical_session_id: secret.id,
    seq: 4,
    kind: 'prompt_submitted',
    turn_id: turnA,
    source_turn_id: steeredSource,
    steered: true,
  }
  const initial = [
    event(1, 'prompt_queued', turnA),
    event(2, 'prompt_submitted', turnA),
    event(3, 'prompt_queued', steeredSource),
    steeredSubmission,
    event(5, 'prompt_queued', turnB),
  ]
  const stopping = event(6, 'prompt_cancel_requested', turnA)
  const completion = [event(7, 'prompt_cancelled', turnA), event(8, 'prompt_submitted', turnB)]
  let replay = [...initial]
  const cancels: { url: string; body: string | null }[] = []
  let releaseStream: () => void = () => {}
  const streamReady = new Promise<void>((resolve) => {
    releaseStream = resolve
  })
  const frame = (entry: { seq: number }) =>
    `id: ${entry.seq}\nevent: session_event\ndata: ${JSON.stringify(entry)}\n\n`
  let firstStream = true
  const cancelPaths = new Set([
    `/api/secret-chats/${secret.id}/turns/${turnA}/cancel`,
    `/api/secret-chats/${secret.id}/turns/${turnB}/cancel`,
  ])
  const staticJson = new Map<string, unknown>([
    ['/api/auth/session', { name: 'reader' }],
    ['/api/cloud/projects', []],
    ['/api/cloud/chats', [chat]],
    [`/api/cloud/chats/${chat.id}/events`, []],
  ])
  const fulfillSecretStream = async (route: import('@playwright/test').Route) => {
    if (!firstStream)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 3600000\n: heartbeat\n\n',
      })
    firstStream = false
    await streamReady
    return route.fulfill({
      contentType: 'text/event-stream',
      body: `retry: 3600000\n${frame(stopping)}`,
    })
  }
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (staticJson.has(url.pathname)) return route.fulfill({ json: staticJson.get(url.pathname) })
    if (url.pathname === `/api/cloud/chats/${chat.id}/stream`)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 3600000\n: heartbeat\n\n',
      })
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST')
      return route.fulfill({ json: { id: secret.id } })
    if (url.pathname === `/api/secret-chats/${secret.id}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({ json: replay.filter((entry) => entry.seq > after) })
    }
    if (url.pathname === `/api/secret-chats/${secret.id}/stream`) return fulfillSecretStream(route)
    if (cancelPaths.has(url.pathname) && route.request().method() === 'POST') {
      cancels.push({ url: url.pathname, body: route.request().postData() })
      return route.fulfill({ json: { requested: true } })
    }
    return route.fulfill({ status: 404 })
  })

  try {
    await openTemporaryChat(page)
    const status = page.getByRole('status', { name: 'Reply status' })
    const stop = page.getByRole('button', { name: 'Stop', exact: true })
    const queue = page.getByRole('list', { name: 'Waiting messages' }).getByRole('listitem')
    await expect(status).toHaveText('Working')
    await expect(queue).toHaveCount(1)
    await expect(stop).toBeEnabled()

    await stop.click()
    await expect.poll(() => cancels.length).toBe(1)
    expect(cancels[0].url.endsWith(`/turns/${turnA}/cancel`)).toBe(true)
    expect(cancels[0].body).toBeNull()
    await expect(stop).toBeDisabled()
    await expect(status).toHaveText('Working')

    releaseStream()
    await expect(status).toHaveText('Stopping')
    await expect(stop).toBeDisabled()

    const leaveAndReturn = async () => {
      const sidebar = page.getByRole('navigation', { name: 'Conversations' })
      await sidebar.getByRole('link', { name: 'Fixture cloud chat' }).click()
      await expect(page.getByRole('heading', { level: 1 })).toHaveText('Fixture cloud chat')
      await expect(status).toHaveCount(0)
      await expect(stop).toHaveCount(0)
      await sidebar.getByRole('link', { name: 'Temporary chat' }).click()
    }

    replay = [...initial, stopping, ...completion]
    await leaveAndReturn()
    await expect(status).toHaveText('Working')
    await expect(queue).toHaveCount(0)
    await expect(stop).toBeEnabled()

    await stop.click()
    await expect.poll(() => cancels.length).toBe(2)
    expect(cancels[1].url.endsWith(`/turns/${turnB}/cancel`)).toBe(true)

    replay = [...replay, event(9, 'prompt_cancelled', turnB)]
    await leaveAndReturn()
    await expect(status).toHaveText('Stopped')
    await expect(stop).toHaveCount(0)
  } finally {
    releaseStream()
  }
})
