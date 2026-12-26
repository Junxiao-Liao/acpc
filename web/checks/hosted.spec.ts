import { expect, test } from '@playwright/test'

import { chooseFromAccountMenu } from './support/actions'
import { expectNoSidewaysScroll, expectNothingStored } from './support/pageChecks'

test('signs in, continues a durable chat and clears it on sign-out', async ({ page }) => {
  const email = 'reader@example.test'
  const project = {
    id: '6cf13a75-b566-4af7-9e79-4ab6147fc6ca',
    title: 'Station notes',
    instructions: '',
    created_at_ms: 1,
  }
  const chat = {
    id: '3dce6441-f26e-49ec-a4f2-a492ef971ced',
    title: 'First conversation',
    project_id: project.id,
    created_at_ms: 2,
  }
  const event = (seq: number, value: Record<string, unknown>) => ({
    logical_session_id: chat.id,
    seq,
    ...value,
  })
  const answer = (text: string) => ({
    kind: 'agent_update',
    update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text } },
  })
  let events = [
    event(1, { kind: 'prompt_submitted', text: 'What is on the board?' }),
    event(2, answer('A note from yesterday.')),
    event(3, { kind: 'prompt_finished' }),
  ]
  let attempt = {}
  let requested = false
  const requests: string[] = []
  const errors: string[] = []
  page.on('pageerror', (error) => errors.push(error.message))
  const handleAuthRoute = (
    url: URL,
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    if (url.pathname === '/api/auth/otp/request' && request.method() === 'POST') {
      expect(request.postDataJSON()).toEqual({ email })
      requested = true
      return route.fulfill({ status: 202, json: { status: 'accepted', resend_after_seconds: 60 } })
    }
    if (url.pathname === '/api/auth/otp/verify' && request.method() === 'POST') {
      expect(requested).toBe(true)
      expect(request.postDataJSON()).toEqual({ email, code: '123456' })
      return route.fulfill({
        json: { email },
        headers: {
          'set-cookie': '__Host-acpc=browser-fixture; Path=/; Secure; HttpOnly; SameSite=Lax',
        },
      })
    }
    return undefined
  }
  const handleChatRoute = (
    url: URL,
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    const selected = `/api/cloud/chats/${chat.id}`
    const after = Number(url.searchParams.get('after_seq') ?? 0)
    if (url.pathname === `${selected}/events`)
      return route.fulfill({ json: events.filter((entry) => entry.seq > after) })
    if (url.pathname === `${selected}/stream`) {
      const body = events
        .filter((entry) => entry.seq > after)
        .map(
          (entry) => `id: ${entry.seq}\nevent: session_event\ndata: ${JSON.stringify(entry)}\n\n`,
        )
        .join('')
      return route.fulfill({ contentType: 'text/event-stream', body })
    }
    if (url.pathname === `${selected}/prompts` && request.method() === 'POST') {
      const body = request.postDataJSON()
      expect(body).toMatchObject({ text: 'Add the next note.', after_seq: 3 })
      expect(body.request_id).toMatch(/^[0-9a-f-]{36}$/)
      const batch = [
        event(4, { kind: 'prompt_submitted', text: 'Add the next note.', turn_id: 'turn-2' }),
        event(5, { ...answer('<b>Saved as text.</b>'), turn_id: 'turn-2' }),
        event(6, { kind: 'prompt_finished', turn_id: 'turn-2' }),
      ]
      events = [...events, ...batch]
      attempt = { request_id: body.request_id, turn_id: 'turn-2' }
      return route.fulfill({ status: 202, json: { ...attempt, status: 'starting', head: 3 } })
    }
    if (url.pathname === `${selected}/attempt`)
      return route.fulfill({ json: { ...attempt, status: 'saved', head: 6 } })
    return route.fulfill({ status: 404, body: 'not found' })
  }
  const handleAuthorizedRoute = (
    url: URL,
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    if (url.pathname === '/api/auth/logout' && request.method() === 'POST') {
      return route.fulfill({
        status: 204,
        headers: {
          'set-cookie': '__Host-acpc=; Path=/; Secure; HttpOnly; SameSite=Lax; Max-Age=0',
        },
      })
    }
    if (url.pathname === '/api/auth/session') return route.fulfill({ json: { email } })
    if (url.pathname === '/api/cloud/projects')
      return route.fulfill({ json: url.searchParams.has('before') ? [] : [project] })
    if (url.pathname === '/api/cloud/chats')
      return route.fulfill({ json: url.searchParams.has('before') ? [] : [chat] })
    return handleChatRoute(url, route, request)
  }
  await page.route('**/api/**', async (route) => {
    const request = route.request()
    const url = new URL(request.url())
    requests.push(`${request.method()} ${url.pathname}`)
    expect(await request.headerValue('authorization')).toBeNull()
    const auth = handleAuthRoute(url, route, request)
    if (auth !== undefined) return auth
    const cookie = await request.headerValue('cookie')
    if (!cookie?.includes('__Host-acpc=browser-fixture'))
      return route.fulfill({ status: 401, body: 'unauthorized' })
    return handleAuthorizedRoute(url, route, request)
  })

  await page.goto('/')
  await page.getByLabel('Email address').fill(email)
  await page.getByRole('button', { name: 'Send code' }).click()
  await page.getByLabel('Verification code').fill('123456')
  await page.getByRole('link', { name: 'Projects', exact: true }).click()
  await page.getByRole('link', { name: /Station notes/ }).click()
  await page
    .getByRole('region', { name: 'Chats' })
    .getByRole('link', { name: /First conversation/ })
    .click()
  await expect(page.getByText('A note from yesterday.')).toBeVisible()
  await page.getByRole('textbox', { name: 'Message' }).fill('Add the next note.')
  await page.getByRole('button', { name: 'Send', exact: true }).click()
  await expect(page.getByText('<b>Saved as text.</b>', { exact: true })).toHaveCount(1)
  expect(requests).toContain(`GET /api/cloud/chats/${chat.id}/stream`)

  await page.setViewportSize({ width: 390, height: 844 })
  await expect(page.getByRole('textbox', { name: 'Message' })).toBeVisible()
  await expectNoSidewaysScroll(page)
  await page.getByRole('button', { name: 'Open navigation' }).click()
  await chooseFromAccountMenu(page, 'Sign out')
  await expect(page.getByLabel('Email address')).toBeVisible()
  await expect(page.getByText('A note from yesterday.')).toHaveCount(0)
  await expectNothingStored(page)
  await page.reload()
  await expect(page.getByLabel('Email address')).toBeVisible()
  expect(errors).toEqual([])
})
