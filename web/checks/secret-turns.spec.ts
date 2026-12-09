import { expect, test } from '@playwright/test'

test('secret chat shows queued prompts and stops the active reply', async ({ page }) => {
  const secret = { id: '7b2e0c3f-3c21-4e9f-9a56-2e6f1c5a8b44' }
  const turnA = 'aa11b2c3-1111-4a11-9a11-aa1111111111'
  const turnB = 'bb22c3d4-2222-4b22-8b22-bb2222222222'
  const event = (seq: number, kind: string, turn: string) => ({ logical_session_id: secret.id, seq, kind, turn_id: turn })
  const initial = [event(1, 'prompt_queued', turnA), event(2, 'prompt_submitted', turnA), event(3, 'prompt_queued', turnB)]
  const cancels: { url: string; body: string | null }[] = []
  let releaseStream: () => void = () => {}
  const streamReady = new Promise<void>((resolve) => {
    releaseStream = resolve
  })
  let releaseCompletion: () => void = () => {}
  const completionReady = new Promise<void>((resolve) => {
    releaseCompletion = resolve
  })
  const frame = (entry: Record<string, unknown>) => `id: ${entry.seq as number}\nevent: session_event\ndata: ${JSON.stringify(entry)}\n\n`
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session') return route.fulfill({ json: { email: 'reader@example.test' } })
    if (url.pathname === '/api/cloud/projects') return route.fulfill({ json: [] })
    if (url.pathname === '/api/cloud/chats') return route.fulfill({ json: [] })
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST') {
      return route.fulfill({ json: { id: secret.id } })
    }
    if (url.pathname === `/api/secret-chats/${secret.id}/events`) {
      return route.fulfill({ json: initial })
    }
    if (url.pathname === `/api/secret-chats/${secret.id}/stream`) {
      const lastEventId = Number(route.request().headers()['last-event-id'] ?? 0)
      if (lastEventId === 4) {
        await completionReady
        const body = 'retry: 60000\n' + frame(event(5, 'prompt_cancelled', turnA)) + frame(event(6, 'prompt_submitted', turnB))
        return route.fulfill({ contentType: 'text/event-stream', body })
      }
      if (lastEventId >= 6) {
        return route.fulfill({ contentType: 'text/event-stream', body: 'retry: 60000\n: heartbeat\n\n' })
      }
      await streamReady
      const body = 'retry: 10\n' + frame(event(4, 'prompt_cancel_requested', turnA))
      return route.fulfill({ contentType: 'text/event-stream', body })
    }
    if (url.pathname === `/api/secret-chats/${secret.id}/turns/${turnA}/cancel` && route.request().method() === 'POST') {
      cancels.push({ url: url.pathname, body: route.request().postData() })
      return route.fulfill({ json: { requested: true } })
    }
    return route.fulfill({ status: 404 })
  })

  try {
    await page.goto('/')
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

    releaseCompletion()
    await expect(turns.getByText('Previous reply cancelled')).toBeVisible()
    await expect(turns.getByText('Reply in progress')).toBeVisible()
    await expect(turns.getByText('1 prompt queued')).toHaveCount(0)
    await expect(turns.getByRole('button', { name: 'Stop reply' })).toBeEnabled()
  } finally {
    releaseStream()
    releaseCompletion()
  }
})
