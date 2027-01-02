import { expect } from '@playwright/test'
import { openTemporaryChat } from './support/actions'
import { expectNothingStored } from './support/pageChecks'
import { test } from './support/test'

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
    outcome: 'accepted',
    answers: [{ question: 'Approach', answer: 'wire-value', answer_label: 'Friendly label' }],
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
        body: 'retry: 3600000\n: heartbeat\n\n',
      })
    firstStream = false
    await streamReady
    const body = `retry: 3600000\nid: 2\nevent: session_event\ndata: ${JSON.stringify(resolved)}\n\n`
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
    if (url.pathname === '/api/auth/session') return route.fulfill({ json: { name: 'reader' } })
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
    await openTemporaryChat(page)
    const region = page.getByRole('region', { name: 'Waiting for your answer' })
    await expect(region).toBeVisible()
    await expect(region.getByText('<b>Ordinary details</b>')).toBeVisible()
    expect(await region.locator('b').count()).toBe(0)
    const next = region.getByRole('button', { name: 'Next', exact: true })
    const warning = region.getByText('Do not enter passwords or keys here.')

    await expect(region.getByText('1 of 6')).toBeVisible()
    await expect(warning).toHaveCount(0)
    await next.click()
    await expect(region.getByText('Answer this question first.')).toBeVisible()
    await region.getByRole('radio', { name: 'Friendly label' }).click()
    await expect(region.getByText('Answer this question first.')).toHaveCount(0)
    await next.click()
    await expect(region.getByRole('radio', { name: 'Yes' })).toBeFocused()
    await page.keyboard.press('ArrowDown')
    await expect(region.getByRole('radio', { name: 'No' })).toBeChecked()
    await next.click()
    await region.getByLabel('Count').fill('0')
    await page.keyboard.press('Enter')
    await region.getByRole('checkbox', { name: 'Alpha' }).click()
    await region.getByRole('checkbox', { name: 'Beta' }).click()
    await next.click()
    await expect(region.getByLabel('Extra detail')).toBeFocused()
    await expect(warning).toBeVisible()
    await region.getByRole('button', { name: 'Back', exact: true }).click()
    await expect(region.getByRole('checkbox', { name: 'Beta' })).toBeChecked()
    await next.click()
    await next.click()
    await region.getByLabel('Note').fill('browser-answer')
    await region.getByRole('button', { name: 'Send answer' }).click()
    await expect.poll(() => decisions.length).toBe(1)
    expect(decisions[0]).toEqual(expected)
    await expect(region.getByText('Check your answers and try again.')).toBeVisible()
    await expect(region.getByRole('button', { name: 'Send answer' })).toBeEnabled()

    await region.getByRole('button', { name: 'Send answer' }).click()
    await expect.poll(() => decisions.length).toBe(2)
    expect(decisions[1]).toEqual(expected)
    await expect(region.getByText('Sent, waiting for confirmation')).toBeVisible()

    releaseStream()
    await expect(page.getByRole('region', { name: 'Waiting for your answer' })).toHaveCount(0)
    await expect(page.getByRole('definition').getByText('Friendly label')).toBeVisible()
    await expect(page.getByText('browser-answer')).toHaveCount(0)
    await expectNothingStored(page)
  } finally {
    releaseStream()
  }
})
