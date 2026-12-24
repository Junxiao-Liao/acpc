import { expect, test } from '@playwright/test'

test('secret chat forms render typed fields and post exact wire values', async ({ page }) => {
  const secret = { id: 'e4f1a2b3-6c7d-4e8f-9a0b-1c2d3e4f5a66' }
  const decisionId = 'f5a6b7c8-7d8e-4f9a-8b0c-2d3e4f5a6b77'
  const requested = {
    logical_session_id: secret.id,
    seq: 1,
    kind: 'elicitation_requested',
    card: { decision_id: decisionId, message: '<b>Ordinary details</b>' },
  }
  const resolved = {
    logical_session_id: secret.id,
    seq: 2,
    kind: 'elicitation_resolved',
    decision_id: decisionId,
  }
  const view = {
    card: { decision_id: decisionId, message: '<b>Ordinary details</b>' },
    fields: [
      {
        name: 'choice',
        kind: 'string',
        required: true,
        title: 'Approach',
        options: [],
        choices: [{ value: 'wire-value', label: 'Friendly label' }],
      },
      {
        name: 'flag',
        kind: 'boolean',
        required: true,
        title: 'Enable flag',
        options: [],
        choices: [],
      },
      { name: 'count', kind: 'integer', required: true, title: 'Count', options: [], choices: [] },
      {
        name: 'tags',
        kind: 'array',
        required: false,
        title: 'Tags',
        options: [],
        choices: [
          { value: 'wire-a', label: 'Alpha' },
          { value: 'wire-b', label: 'Beta' },
        ],
      },
      {
        name: 'optional',
        kind: 'string',
        required: false,
        title: 'Extra detail',
        options: [],
        choices: [],
      },
      { name: 'note', kind: 'string', required: true, title: 'Note', options: [], choices: [] },
    ],
  }
  const decisions: unknown[] = []
  let formOpen = true
  let releaseStream: () => void = () => {}
  const streamReady = new Promise<void>((resolve) => {
    releaseStream = resolve
  })
  let firstStream = true
  const fulfillStream = async (route: import('@playwright/test').Route) => {
    if (!firstStream)
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 60000\n: heartbeat\n\n',
      })
    firstStream = false
    await streamReady
    const body = `retry: 60000\nid: 2\nevent: session_event\ndata: ${JSON.stringify(resolved)}\n\n`
    return route.fulfill({ contentType: 'text/event-stream', body })
  }
  const fulfillForm = (route: import('@playwright/test').Route) => {
    if (route.request().method() === 'GET') {
      return route.fulfill(formOpen ? { json: view } : { status: 404 })
    }
    decisions.push(route.request().postDataJSON())
    if (decisions.length === 1) return route.fulfill({ json: { status: 'invalid' } })
    formOpen = false
    return route.fulfill({ json: { status: 'resolved' } })
  }
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (url.pathname === '/api/cloud/projects' || url.pathname === '/api/cloud/chats')
      return route.fulfill({ json: [] })
    if (url.pathname === '/api/secret-chats' && route.request().method() === 'POST')
      return route.fulfill({ json: { id: secret.id } })
    if (url.pathname === `/api/secret-chats/${secret.id}/events`) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({
        json: [requested, resolved].filter(
          (entry) => entry.seq > after && (entry.seq === 1 || !formOpen),
        ),
      })
    }
    if (url.pathname === `/api/secret-chats/${secret.id}/stream`) return fulfillStream(route)
    if (url.pathname === `/api/secret-chats/${secret.id}/forms/${decisionId}`)
      return fulfillForm(route)
    return route.fulfill({ status: 404 })
  })

  const expected = {
    action: 'accept',
    content: {
      choice: 'wire-value',
      flag: false,
      count: 0,
      tags: ['wire-a', 'wire-b'],
      note: 'browser-answer',
    },
  }
  try {
    await page.goto('/')
    await page.getByText('More actions').click()
    await page.getByRole('button', { name: 'New Secret Chat' }).click()
    const region = page.getByRole('region', { name: 'Pending decisions' })
    await expect(region).toBeVisible()
    await expect(region.getByText('<b>Ordinary details</b>')).toBeVisible()
    expect(await region.locator('b').count()).toBe(0)
    await expect(region.getByText('Do not enter credentials or secrets.')).toBeVisible()

    await region.getByLabel(/Approach/).selectOption({ label: 'Friendly label' })
    await region.getByLabel(/Enable flag/).selectOption({ label: 'No' })
    await region.getByLabel(/Count/).fill('0')
    await region.getByLabel(/Tags/).selectOption([{ label: 'Alpha' }, { label: 'Beta' }])
    await region.getByLabel(/Note/).fill('browser-answer')
    await region.getByRole('button', { name: 'Submit answers' }).click()
    await expect.poll(() => decisions.length).toBe(1)
    expect(decisions[0]).toEqual(expected)
    await expect(region.getByText('Check the form fields and try again.')).toBeVisible()
    await expect(region.getByRole('button', { name: 'Submit answers' })).toBeEnabled()

    await region.getByRole('button', { name: 'Submit answers' }).click()
    await expect.poll(() => decisions.length).toBe(2)
    expect(decisions[1]).toEqual(expected)
    await expect(region.getByText('Waiting for confirmation.')).toBeVisible()

    releaseStream()
    await expect(page.getByRole('region', { name: 'Pending decisions' })).toHaveCount(0)
    await expect(page.getByText('browser-answer')).toHaveCount(0)
    expect(await page.evaluate(() => localStorage.length + sessionStorage.length)).toBe(0)
  } finally {
    releaseStream()
  }
})
