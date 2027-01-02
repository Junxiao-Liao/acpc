import { expect } from '@playwright/test'
import { chooseFromTitleMenu } from './support/actions'
import { test } from './support/test'

test('renders Mermaid SVG, CSV, and JSON previews in opaque sandbox and operates sessions and project notes', async ({
  page,
}) => {
  const project = {
    id: '11111111-1111-4111-8111-111111111111',
    title: 'Field Ops',
    instructions: 'Keep reports brief.',
    default_harness: 'lh',
    default_model: 'model-alpha',
    created_at_ms: 10,
  }
  const chat = {
    id: '22222222-2222-4222-8222-222222222222',
    title: 'Diagram review',
    project_id: project.id,
    created_at_ms: 20,
  }
  const work = {
    id: '33333333-3333-4333-8333-333333333333',
    title: 'Local TUI Session',
    harness: 'lh',
    cwd: '/work/repo',
    origin: 'local',
    active: true,
    created_at_ms: 30,
    bridge_capabilities: ['set_mode'],
    controls: {
      models: [
        { id: 'model-alpha', name: 'Alpha Fast' },
        { id: 'model-beta', name: 'Beta Reasoning' },
      ],
      current_model: 'model-alpha',
      mode_choices: [
        { value: 'manual', name: 'Manual' },
        { value: 'auto', name: 'Auto' },
      ],
      config_options: [
        {
          id: 'thought-level',
          name: 'Effort',
          category: 'thought_level',
          kind: {
            type: 'select',
            current_value: 'medium',
            options: [
              { value: 'low', name: 'Low' },
              { value: 'medium', name: 'Medium' },
              { value: 'high', name: 'High' },
            ],
          },
        },
      ],
      commands: [],
    },
  }
  const decisionId = '44444444-4444-4444-8444-444444444444'
  const files: Array<{
    id: string
    project_id: string
    name: string
    content: string
    created_at_ms: number
  }> = []
  let chosenModel = ''
  let chosenEffort = ''
  let chosenMode = ''
  let approvedDecision = ''

  const richMessage = [
    'Architecture diagram and tables:',
    '```mermaid',
    'flowchart LR',
    '  Lead["Lead Agent"] --> Worker["Worker Harness"]',
    '```',
    '```csv',
    'Service,Status',
    'Core,Ready',
    '```',
    '```json',
    '{"mode":"2-tier","workers":["alpha"]}',
    '```',
  ].join('\n')

  const chatEvents = [
    { logical_session_id: chat.id, seq: 1, kind: 'prompt_submitted', text: 'Render artifacts' },
    {
      logical_session_id: chat.id,
      seq: 2,
      kind: 'agent_update',
      update: {
        sessionUpdate: 'agent_message_chunk',
        content: { type: 'text', text: richMessage },
      },
    },
    { logical_session_id: chat.id, seq: 3, kind: 'prompt_finished' },
  ]

  const workEvents = [
    {
      logical_session_id: work.id,
      seq: 1,
      kind: 'permission_requested',
      card: {
        decision_id: decisionId,
        title: 'Run cargo check',
        can_approve: true,
        can_deny: true,
        can_always_this_session: true,
      },
    },
    {
      logical_session_id: work.id,
      seq: 2,
      kind: 'orchestration_update',
      session_id: 'worker-1',
      update: {
        sessionUpdate: 'subagent_update',
        sessionId: 'worker-1',
        title: 'Scout worker',
        state: { state: 'running' },
      },
    },
    {
      logical_session_id: work.id,
      seq: 3,
      kind: 'agent_update',
      update: {
        sessionUpdate: 'usage_update',
        used: 1200,
        size: 64000,
        cost: { amount: 0.0125, currency: 'USD' },
      },
    },
    {
      logical_session_id: work.id,
      seq: 4,
      kind: 'orchestration_update',
      session_id: work.id,
      update: {
        sessionUpdate: 'config_option_update',
        configOptions: [
          {
            configId: 'thought-level',
            category: 'thought_level',
            type: 'select',
            currentValue: 'low',
            options: [
              {
                name: 'Fast levels',
                options: [
                  { value: 'low', name: 'Low' },
                  { value: 'medium', name: 'Medium' },
                ],
              },
              { value: 'high', name: 'High' },
            ],
          },
        ],
      },
    },
  ]

  const staticGets = new Map<string, unknown>([
    ['/api/auth/session', { name: 'ops' }],
    ['/api/push/vapid-key', { public_key: 'BTestKey' }],
    ['/api/cloud/projects', [project]],
    [`/api/cloud/projects/${project.id}/files`, files],
    ['/api/cloud/chats', [chat]],
    ['/api/works', [work]],
  ])
  const fulfillWorkAction = (url: URL, route: import('@playwright/test').Route) => {
    if (url.pathname === `/api/works/${work.id}/model`) {
      chosenModel = (route.request().postDataJSON() as { model_id: string }).model_id
      return route.fulfill({ json: { model: chosenModel } })
    }
    if (url.pathname === `/api/works/${work.id}/effort`) {
      chosenEffort = (route.request().postDataJSON() as { thought_level: string }).thought_level
      return route.fulfill({ json: { thought_level: chosenEffort } })
    }
    if (url.pathname === `/api/works/${work.id}/mode`) {
      chosenMode = (route.request().postDataJSON() as { mode_id: string }).mode_id
      return route.fulfill({ json: { mode: chosenMode } })
    }
    if (url.pathname === `/api/works/${work.id}/permissions/${decisionId}`) {
      approvedDecision = (route.request().postDataJSON() as { decision: string }).decision
      workEvents.push({
        logical_session_id: work.id,
        seq: 5,
        kind: 'permission_resolved',
        decision_id: decisionId,
      } as never)
      return route.fulfill({ json: { status: 'resolved' } })
    }
    return route.fulfill({ status: 404 })
  }
  const fulfillWorkModels = (url: URL, route: import('@playwright/test').Route) => {
    const q = (url.searchParams.get('q') ?? '').trim().toLowerCase()
    const all = [
      { id: 'model-alpha', name: 'Alpha Fast' },
      { id: 'model-beta', name: 'Beta Reasoning' },
    ]
    const matches =
      q === '' ? all : all.filter((m) => m.id.includes(q) || m.name.toLowerCase().includes(q))
    return route.fulfill({ json: { matches, total_available: all.length } })
  }
  const fulfillAfterSeq = (
    url: URL,
    route: import('@playwright/test').Route,
    items: Array<{ seq: number }>,
  ) => {
    const after = Number(url.searchParams.get('after_seq') ?? 0)
    return route.fulfill({ json: items.filter((entry) => entry.seq > after) })
  }
  const fulfillWorkRoute = (url: URL, method: string, route: import('@playwright/test').Route) => {
    if (url.pathname === `/api/cloud/chats/${chat.id}/events`)
      return fulfillAfterSeq(url, route, chatEvents)
    if (url.pathname === `/api/works/${work.id}/events`)
      return fulfillAfterSeq(url, route, workEvents)
    if (url.pathname === `/api/works/${work.id}/models`) return fulfillWorkModels(url, route)
    if (url.pathname.endsWith('/stream') || url.pathname === '/api/cloud/catalog/changes') {
      return route.fulfill({ contentType: 'text/event-stream', body: ': fixture\n\n' })
    }
    return method === 'POST' ? fulfillWorkAction(url, route) : route.fulfill({ status: 404 })
  }
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    const method = route.request().method()
    if (method === 'GET' && staticGets.has(url.pathname))
      return route.fulfill({ json: staticGets.get(url.pathname) })
    if (url.pathname === `/api/cloud/projects/${project.id}/files` && method === 'POST') {
      const body = route.request().postDataJSON() as { name: string; content: string }
      const created = {
        id: '55555555-5555-4555-8555-555555555555',
        project_id: project.id,
        name: body.name,
        content: body.content,
        created_at_ms: 40,
      }
      files.push(created)
      return route.fulfill({ status: 201, json: created })
    }
    return fulfillWorkRoute(url, method, route)
  })

  await page.goto('/#/projects')
  await page.getByRole('link', { name: /Field Ops/ }).click()
  await page.getByRole('button', { name: 'Add file' }).click()
  const addFile = page.getByRole('dialog', { name: 'Add file' })
  await addFile.getByLabel('Name').fill('checklist.md')
  await addFile.getByLabel('Text').fill('# Launch checklist')
  await addFile.getByRole('button', { name: 'Add file' }).click()
  await expect(addFile).toHaveCount(0)
  await expect(page.getByRole('region', { name: 'Files' })).toContainText('checklist.md')

  const chats = page.getByRole('region', { name: 'Chats' })
  await chats.getByRole('link', { name: /Diagram review/ }).click()
  await page.getByRole('heading', { level: 1 }).getByRole('button').click()
  await expect(page.getByRole('menuitem', { name: 'Delete chat' })).toBeVisible()
  await expect(page.getByRole('menuitem', { name: 'Change harness' })).toHaveCount(0)
  await page.keyboard.press('Escape')

  const pane = page.getByLabel(/ preview$/)
  const frame = pane.frameLocator('iframe')

  await page.getByRole('button', { name: 'Preview Mermaid', exact: true }).click()
  await expect(pane.locator('iframe')).toHaveAttribute('sandbox', '')
  await expect(frame.locator('svg')).toBeVisible()
  await expect(frame.locator('svg foreignObject')).toHaveCount(0)
  await expect(frame.getByText('Lead Agent')).toBeVisible()
  await expect(frame.getByText('Worker Harness')).toBeVisible()

  await page.getByRole('button', { name: 'Preview CSV table', exact: true }).click()
  await expect(frame.getByRole('cell', { name: 'Ready' })).toBeVisible()

  await page.getByRole('button', { name: 'Preview JSON', exact: true }).click()
  await expect(frame.getByText('2-tier')).toBeVisible()

  await page.getByRole('link', { name: /Local TUI Session/ }).click()
  await chooseFromTitleMenu(page, 'Details')
  const details = page.getByLabel('Conversation details')
  await expect(details).toContainText('Scout worker')
  await expect(details.getByRole('region', { name: 'Session usage' })).toContainText('1.2k of 64k')
  await details.getByRole('button', { name: 'Close' }).click()
  await expect(details).toHaveCount(0)
  await page.getByRole('heading', { level: 1 }).getByRole('button').click()
  await expect(page.getByRole('menuitem', { name: 'Change harness' })).toBeVisible()
  await page.keyboard.press('Escape')

  await page.getByLabel('Message').click()
  await page.getByRole('button', { name: 'Model: Alpha Fast Low · lh' }).click()
  const models = page.getByRole('dialog', { name: 'Choose model and effort' })
  await expect(models.getByRole('option', { name: /Alpha Fast/ })).toBeVisible()
  await models.getByRole('radio', { name: 'Medium' }).click()
  await expect.poll(() => chosenEffort).toBe('medium')
  await expect(page.getByRole('button', { name: 'Model: Alpha Fast Medium · lh' })).toBeVisible()
  await page.getByLabel('Search models').fill('beta')
  await expect(models.getByRole('option')).toHaveCount(1)
  await page.getByLabel('Search models').press('Enter')
  await expect.poll(() => chosenModel).toBe('model-beta')
  await expect(models).toHaveCount(0)
  const changed = page.getByRole('button', { name: 'Model: Beta Reasoning Medium · lh' })
  await changed.click()
  await expect(models).toBeVisible()
  await page.getByLabel('Search models').press('Escape')
  await expect(models).toHaveCount(0)
  await expect(changed).toBeFocused()

  await page.getByRole('button', { name: 'Approval mode: Manual' }).click()
  await expect(page.getByRole('menuitemradio')).toHaveText([/^Manual/, /^Auto/])
  await page.getByRole('menuitemradio', { name: 'Auto' }).click()
  await expect.poll(() => chosenMode).toBe('auto')

  await page.getByRole('button', { name: 'Allow once', exact: true }).click()
  await expect.poll(() => approvedDecision).toBe('approve')
})
