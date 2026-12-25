import { expect, test } from '@playwright/test'

test('previews transcript artifacts without active content or network access', async ({ page }) => {
  const chat = {
    id: '3dce6441-f26e-49ec-a4f2-a492ef971ced',
    title: 'Preview samples',
    project_id: null,
    created_at_ms: 1,
  }
  const code = [
    'Here are the samples.',
    '```html',
    '<h1>Station report</h1>',
    '<details><summary>Expand the report</summary><p>Rain on the west platform.</p></details>',
    '<script>document.body.textContent = "Unexpected script output"</script>',
    '<img src="/preview-resource" alt="network image">',
    '<a href="/preview-destination">Example link text</a>',
    '```',
    '```svg',
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 90 40"><title>Station drawing</title>',
    '<rect x="0" y="0" width="90" height="40" fill="#164e43"/>',
    '<image href="/preview-resource" width="90" height="40"/>',
    '</svg>',
    '```',
    '```javascript',
    'const status = "Station open";',
    '```',
    '```markdown',
    '# Shift handover',
    '',
    '**Doors checked.** [Platform map](/preview-markdown-link)',
    '',
    '![Station icon](/preview-markdown-image)',
    '',
    '| Platform | Status |',
    '| --- | --- |',
    '| West | Open |',
    '',
    '    echo ready',
    '',
    '<img src="/preview-markdown-raw" alt="not rendered">',
    '```',
  ].join('\n')
  const events = [
    { kind: 'prompt_submitted', seq: 1, text: 'Show the station samples.' },
    {
      kind: 'agent_update',
      seq: 2,
      update: { sessionUpdate: 'agent_message_chunk', content: { type: 'text', text: code } },
    },
    { kind: 'prompt_finished', seq: 3 },
  ].map((event) => ({ ...event, logical_session_id: chat.id }))
  const attempted: string[] = []
  await page.route('**/preview-*', async (route) => {
    attempted.push(route.request().url())
    await route.abort()
  })
  await page.route(
    (url) => url.pathname === '/',
    async (route) => {
      const response = await route.fetch()
      await route.fulfill({
        response,
        headers: {
          ...response.headers(),
          'content-security-policy':
            "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'",
        },
      })
    },
  )
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (url.pathname === '/api/auth/session')
      return route.fulfill({ json: { email: 'reader@example.test' } })
    if (url.pathname === '/api/cloud/projects') return route.fulfill({ json: [] })
    if (url.pathname === '/api/cloud/chats') return route.fulfill({ json: [chat] })
    if (url.pathname.endsWith('/events')) {
      const after = Number(url.searchParams.get('after_seq') ?? 0)
      return route.fulfill({ json: events.filter((entry) => entry.seq > after) })
    }
    if (url.pathname.endsWith('/stream')) {
      return route.fulfill({ contentType: 'text/event-stream', body: ': fixture\n\n' })
    }
    return route.fulfill({ status: 404 })
  })

  await page.goto('/')
  await page.getByRole('link', { name: 'Preview samples' }).click()
  await expect(page.locator('iframe')).toHaveCount(0)
  await page.getByRole('button', { name: 'Preview HTML 1', exact: true }).click()
  const pane = page.getByLabel('Artifact preview')
  const iframe = pane.locator('iframe')
  await expect(iframe).toHaveAttribute('sandbox', '')
  const frame = pane.frameLocator('iframe')
  await expect(frame.getByRole('heading', { name: 'Station report' })).toBeVisible()
  await frame.getByText('Expand the report').click()
  await expect(frame.getByText('Rain on the west platform.')).toBeVisible()
  await expect(frame.locator('script, img, a[href], form')).toHaveCount(0)
  expect(await iframe.evaluate((node) => (node as HTMLIFrameElement).contentDocument)).toBeNull()
  await pane.getByRole('tab', { name: 'Source' }).click()
  await expect(pane.locator('pre code')).toContainText('<h1>Station report</h1>')

  await page.getByRole('button', { name: 'Preview SVG 2', exact: true }).click()
  await expect(frame.locator('svg rect')).toBeVisible()
  await expect(frame.locator('svg image')).toHaveCount(0)
  await page.getByRole('button', { name: 'Preview JavaScript 3', exact: true }).click()
  await expect(pane.locator('pre code')).toHaveText('const status = "Station open";')
  await expect(pane.locator('iframe')).toHaveCount(0)
  await page.getByRole('button', { name: 'Preview Markdown 4', exact: true }).click()
  await expect(iframe).toHaveAttribute('sandbox', '')
  await expect(frame.getByRole('heading', { name: 'Shift handover' })).toBeVisible()
  await expect(frame.locator('strong')).toHaveText('Doors checked.')
  await expect(frame.getByText('Platform map')).toBeVisible()
  await expect(frame.getByText('Station icon')).toBeVisible()
  await expect(frame.getByRole('cell', { name: 'Open' })).toBeVisible()
  await expect(frame.locator('pre code')).toHaveText('echo ready')
  await expect(
    frame.getByText('<img src="/preview-markdown-raw" alt="not rendered">', { exact: true }),
  ).toBeVisible()
  await expect(frame.locator('img, a, script')).toHaveCount(0)
  expect(await iframe.evaluate((node) => (node as HTMLIFrameElement).contentDocument)).toBeNull()
  await page.getByRole('button', { name: 'Close', exact: true }).click()
  await expect(pane).toHaveCount(0)
  expect(attempted).toEqual([])
})
