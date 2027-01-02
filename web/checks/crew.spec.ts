import { expect, type Locator, type Page } from '@playwright/test'
import { openTemporaryChat } from './support/actions'
import { mockTemporaryChat, sessionEvent } from './support/api'
import { test } from './support/test'
import { openWorkerRows, workerHistory } from './support/workers'

const ROOT = '8f51986f-3f7d-4d94-b474-1f6d8b3e4a11'
const RUNNING = { state: 'running' }
const { chunk, message, update, usage, worker } = workerHistory(ROOT)

const MODEL = { harness_id: 'lh', model_id: 'model-alpha', effort: 'medium' }
const PLANNER = 'middle-projection-1'
const HELPER = 'worker-projection-1'

const CREW_EVENTS = [
  sessionEvent(ROOT, 1, { kind: 'prompt_submitted', text: 'Inspect the branch.' }),
  chunk(2, ROOT, 'lead-message', 'Lead root '),
  chunk(3, ROOT, 'lead-message', 'reply'),
  worker(4, PLANNER, 'planner', 1, RUNNING, { tier: 'middle', ...MODEL }),
  message(5, PLANNER, ROOT, PLANNER, 'Coordinate the worker tree.'),
  worker(6, HELPER, 'helper', 2, RUNNING, { parent_session_id: PLANNER, ...MODEL }),
  message(7, HELPER, PLANNER, HELPER, 'Inspect the worker tree.', PLANNER),
  chunk(8, HELPER, 'worker-message', 'worker hidden stream'),
  update(9, HELPER, {
    sessionUpdate: 'tool_call',
    toolCallId: 'read-1',
    title: 'Read crew files',
    status: 'in_progress',
  }),
  usage(10, HELPER, 40, 0.2, {
    tier: 'worker',
    worker_name: 'helper',
    parent_session_id: PLANNER,
    spawn_seq: 2,
  }),
  usage(11, ROOT, 100, 0.3, { tier: 'lead' }),
  sessionEvent(ROOT, 12, {
    kind: 'permission_requested',
    card: {
      decision_id: '9f51986f-3f7d-4d94-b474-1f6d8b3e4a11',
      title: 'Run worker command',
      can_approve: true,
      can_deny: true,
      can_always_this_session: false,
      origin: 'Worker · helper',
    },
  }),
  message(13, PLANNER, HELPER, PLANNER, 'worker report complete', PLANNER),
  update(14, ROOT, {
    sessionUpdate: 'tool_call',
    toolCallId: 'lead-tool',
    title: 'Lead review',
    status: 'in_progress',
  }),
]

async function chooseFromPanelTitle(panel: Locator, page: Page, name: string | RegExp) {
  await panel.getByRole('heading', { level: 2 }).getByRole('button').click()
  await page.getByRole('menuitem', { name }).click()
}

test('the answer stays free of worker output, and the details show the worker tree', async ({
  page,
}) => {
  await mockTemporaryChat(page, ROOT, () => CREW_EVENTS)
  await openTemporaryChat(page)

  const transcript = page.getByRole('list', { name: 'Transcript' })
  await expect(transcript.getByText('Lead root reply')).toBeVisible()
  await expect(transcript.getByText('worker hidden stream')).toHaveCount(0)
  const helper = transcript.getByRole('listitem').filter({ hasText: 'helper' }).last()
  await expect(helper).toHaveText(/^helperWaiting for you$/)
  const planner = transcript.getByRole('listitem').filter({ hasText: 'planner' }).last()
  await expect(planner).toHaveText(/^plannerRunning( \d.*)?$/i)
  for (const progress of ['Read crew files', 'Inspect the worker tree.', 'worker report complete'])
    await expect(transcript.getByText(progress)).toHaveCount(0)
  await expect(transcript.getByText('Lead review')).toBeVisible()
  await expect(page.getByRole('region', { name: 'Waiting for your answer' })).toContainText(
    'Worker · helper',
  )
  await expect(
    page.getByRole('button', { name: 'Workers: 2 running, 1 waiting for you' }),
  ).toBeVisible()

  const rows = await openWorkerRows(page)
  await expect(rows).toHaveCount(2)
  await expect(rows.nth(0)).toContainText('planner')
  await expect(rows.nth(1)).toContainText('helper')
  await expect(rows.nth(1)).toContainText('Waiting for you')
  await expect(rows.nth(1)).toContainText('40 of 1k')
  await expect(rows.nth(1)).toContainText('$0.20')

  const total = page.getByRole('region', { name: 'Session usage' })
  await expect(total).toContainText('100 of 1k')
  await expect(total).toContainText('$0.30')
  await expect(total).not.toContainText('$0.50')
  await expect(total).not.toContainText('helper')
})

test('what a worker tells the lead stays folded where it arrived until it is opened', async ({
  page,
}) => {
  const reported = [
    sessionEvent(ROOT, 1, { kind: 'prompt_submitted', text: 'Inspect the branch.' }),
    chunk(2, ROOT, 'first', 'Two workers look at it.'),
    worker(3, PLANNER, 'planner', 1, RUNNING),
    message(4, PLANNER, ROOT, PLANNER, 'Read every file.'),
    message(5, ROOT, PLANNER, ROOT, 'Two files differ.\n\n- main.rs\n- **parser.rs**', ROOT, {
      worker_name: 'planner',
    }),
    chunk(6, ROOT, 'second', 'The first one reported.'),
    message(7, ROOT, HELPER, ROOT, "worker 'helper' failed: the provider is overloaded", ROOT, {
      worker_name: 'helper',
      terminalStopReason: 'error',
    }),
    sessionEvent(ROOT, 8, { kind: 'prompt_finished' }),
  ]
  await page.setViewportSize({ width: 390, height: 844 })
  await mockTemporaryChat(page, ROOT, () => reported)
  await openTemporaryChat(page)

  const transcript = page.getByRole('list', { name: 'Transcript' })
  await expect(transcript).toContainText(
    /Two workers look at it\..*planner: Two files differ\..*The first one reported\..*helper: the provider is overloaded.*Failed/s,
  )
  await expect(transcript.getByText('Read every file.')).toHaveCount(0)
  await expect(transcript.getByText('parser.rs')).toHaveCount(0)
  const report = transcript.getByRole('button', { name: /^planner/, expanded: false })
  const failure = transcript.getByRole('button', { name: /^helper/, expanded: false })
  await expect(async () => {
    const heightOf = async (row: Locator) => (await row.boundingBox())?.height
    expect(await heightOf(report)).toBe(await heightOf(failure))
  }).toPass()
  await report.click()
  await expect(transcript.locator('strong', { hasText: 'parser.rs' })).toBeVisible()
  await expect(transcript.getByText('Two files differ.')).toHaveCount(1)
  await transcript.getByRole('button', { name: 'planner', expanded: true }).click()
  await expect(transcript.getByText('parser.rs')).toHaveCount(0)
})

test('a worker opens beside the conversation and its name leads to the other workers', async ({
  page,
}) => {
  await mockTemporaryChat(page, ROOT, () => CREW_EVENTS)
  await openTemporaryChat(page)
  const helper = page
    .getByRole('list', { name: 'Transcript' })
    .getByRole('button', { name: /helper/ })
  await helper.click()
  const helperPanel = page.getByLabel('Worker helper')
  const itsConversation = helperPanel.getByRole('list', { name: 'Conversation of the worker' })
  await expect(itsConversation.getByText('Inspect the worker tree.')).toBeVisible()
  await expect(itsConversation.getByText('worker hidden stream')).toBeVisible()
  await expect(itsConversation.getByText('worker report complete')).toBeVisible()
  await expect(itsConversation.getByText('Read crew files')).toBeVisible()
  await expect(helperPanel).toContainText('Model Alpha in lh · Medium')
  await page.keyboard.press('Escape')
  await expect(helperPanel).toHaveCount(0)
  await expect(helper).toBeFocused()

  await helper.click()
  await chooseFromPanelTitle(helperPanel, page, /planner/)
  const plannerPanel = page.getByLabel('Worker planner')
  await expect(plannerPanel.getByText('Coordinate the worker tree.')).toBeVisible()
  await expect(plannerPanel.getByText('worker report complete')).toHaveCount(0)
  await chooseFromPanelTitle(plannerPanel, page, 'Details')
  await expect(plannerPanel).toHaveCount(0)
  await expect(page.getByLabel('Conversation details')).toBeVisible()
})

test('on a phone the panel stays open from page to page and closes with the back button', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await mockTemporaryChat(page, ROOT, () => CREW_EVENTS)
  await openTemporaryChat(page)
  const conversation = page.getByRole('list', { name: 'Transcript' })
  await expect(conversation.getByText('Lead root reply')).toBeVisible()
  const address = page.url()

  const rows = await openWorkerRows(page)
  await rows.nth(1).getByRole('button').click()
  const helperPanel = page.getByLabel('Worker helper')
  await chooseFromPanelTitle(helperPanel, page, /planner/)
  await chooseFromPanelTitle(page.getByLabel('Worker planner'), page, 'Details')
  await expect(page.getByLabel('Conversation details')).toBeVisible()

  await page.goBack()
  await expect(page.getByLabel('Conversation details')).toHaveCount(0)
  await expect(conversation.getByText('Lead root reply')).toBeVisible()
  expect(page.url()).toBe(address)
})

test('an unknown lead cost is not replaced by the sum of the workers, who keep their own', async ({
  page,
}) => {
  const events = [
    sessionEvent(ROOT, 1, { kind: 'prompt_submitted', text: 'Check usage rollup.' }),
    usage(2, ROOT, 102, 0.3, { tier: 'lead' }),
    usage(3, 'middle-worker', 103, 0.1, { tier: 'middle', worker_name: 'planner', spawn_seq: 1 }),
    usage(4, 'leaf-worker', 104, 0.2, { tier: 'worker', worker_name: 'helper', spawn_seq: 2 }),
    usage(5, ROOT, 105, null, { tier: 'lead' }),
  ]
  await mockTemporaryChat(page, ROOT, () => events)
  await openTemporaryChat(page)

  const rows = await openWorkerRows(page)
  const total = page.getByRole('region', { name: 'Session usage' })
  await expect(total).toContainText('105 of 1k')
  await expect(total).not.toContainText('$')
  await expect(rows.nth(0)).toContainText('planner')
  await expect(rows.nth(0)).toContainText('$0.10')
  await expect(rows.nth(1)).toContainText('helper')
  await expect(rows.nth(1)).toContainText('$0.20')
})
