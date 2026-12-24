import { expect, test } from '@playwright/test'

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
    ['/api/auth/session', { email: 'reader@example.test' }],
    ['/api/cloud/projects', []],
    ['/api/cloud/chats', [chat]],
    [`/api/cloud/chats/${chat.id}/events`, []],
  ])
  const fulfillSecretStream = async (route: import('@playwright/test').Route) => {
    if (!firstStream)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    firstStream = false
    await streamReady
    return route.fulfill({
      contentType: 'text/event-stream',
      body: `retry: 60000\n${frame(stopping)}`,
    })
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
    await page.goto('/')
    await page.getByText('More actions').click()
    await page.getByRole('button', { name: 'New Secret Chat' }).click()
    const turns = page.getByRole('region', { name: 'Secret Chat turns' })
    await expect(turns.getByText('Reply in progress')).toBeVisible()
    await expect(turns.getByText('1 prompt queued')).toBeVisible()
    await expect(turns.getByRole('button', { name: 'Stop reply' })).toBeEnabled()

    await turns.getByRole('button', { name: 'Stop reply' }).click()
    await expect.poll(() => cancels.length).toBe(1)
    expect(cancels[0].url.endsWith(`/turns/${turnA}/cancel`)).toBe(true)
    expect(cancels[0].body).toBeNull()
    await expect(turns.getByRole('button', { name: 'Stop reply' })).toBeDisabled()
    await expect(turns.getByText('Stopping reply')).toHaveCount(0)
    await expect(turns.getByText('Reply cancelled', { exact: true })).toHaveCount(0)
    await expect(turns.getByText('Previous reply cancelled')).toHaveCount(0)

    releaseStream()
    await expect(turns.getByText('Stopping reply')).toBeVisible()
    await expect(turns.getByRole('button', { name: 'Stop requested' })).toBeDisabled()
    await expect(turns.getByText('Reply cancelled', { exact: true })).toHaveCount(0)

    replay = [...initial, stopping, ...completion]
    await page.getByRole('button', { name: 'Fixture cloud chat' }).click()
    await expect(page.getByRole('region', { name: 'Secret Chat turns' })).toHaveCount(0)
    await page.getByRole('button', { name: 'Secret chat', exact: true }).click()
    const revisited = page.getByRole('region', { name: 'Secret Chat turns' })
    await expect(revisited.getByText('Previous reply cancelled')).toBeVisible()
    await expect(revisited.getByText('Reply in progress')).toBeVisible()
    await expect(revisited.getByText('1 prompt queued')).toHaveCount(0)
    await expect(revisited.getByRole('button', { name: 'Stop reply' })).toBeEnabled()

    await revisited.getByRole('button', { name: 'Stop reply' }).click()
    await expect.poll(() => cancels.length).toBe(2)
    expect(cancels[1].url.endsWith(`/turns/${turnB}/cancel`)).toBe(true)
  } finally {
    releaseStream()
  }
})
