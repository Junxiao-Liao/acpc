import { expect } from '@playwright/test'
import { test } from './support/test'

test('composer slash commands and file completion are fuzzy accessible and dispatch cleanly', async ({
  page,
}) => {
  const work = {
    id: '55555555-5555-4555-8555-555555555555',
    title: 'Composer fixture work',
    harness: 'fixture',
    cwd: '/work/repo',
    origin: 'local',
    active: true,
    created_at_ms: 30,
    bridge_capabilities: ['file_search'],
    controls: {
      models: [{ id: 'fixture-model', name: 'Fixture Model' }],
      current_model: 'fixture-model',
      config_options: [],
      commands: [
        { name: 'models', description: 'Search the harness model catalog', input_hint: '<query>' },
        { name: 'help', description: 'Harness-native help' },
        { name: 'compact', description: 'Compact harness context', input_hint: '<instructions>' },
      ],
    },
  }
  const promptTexts: string[] = []
  const fileQueries: string[] = []
  const asked = (query: string) => fileQueries.filter((earlier) => earlier === query).length
  const files = (query: string) => {
    if (query === 'slow') {
      return asked(query) > 1 ? ['slow/first.rs', 'slow/found_later.rs'] : ['slow/first.rs']
    }
    if (query === 'cst') return ['core/src/alpha_story.rs']
    if (query === 'alpha') {
      return [
        'core/src/alpha_rank.rs',
        'target/generated/alpha_target.rs',
        'ignored/alpha_ignored.rs',
      ]
    }
    if (query === 'many') return Array.from({ length: 60 }, (_, index) => `many/file-${index}.rs`)
    if (query === 'long') {
      return [
        'deeply/nested/directories/for/file/completion/with/a/very/descriptive/long_file_name_target.rs',
      ]
    }
    return []
  }
  const staticResponses = new Map<string, unknown>([
    ['/api/auth/session', { name: 'reader' }],
    ['/api/cloud/projects', []],
    ['/api/cloud/chats', []],
    ['/api/attention', []],
    [`/api/works/${work.id}/events`, []],
  ])
  const streamPaths = new Set([
    `/api/works/${work.id}/stream`,
    '/api/cloud/catalog/changes',
    '/api/live/changes',
  ])
  const handleDynamicRoute = (url: URL, route: import('@playwright/test').Route) => {
    if (/^\/api\/(?:sessions|works|cloud\/chats|secret-chats)\/[^/]+\/files$/.test(url.pathname)) {
      const query = url.searchParams.get('q') ?? ''
      fileQueries.push(query)
      return route.fulfill({
        json: {
          scanning: query === 'slow' && asked(query) < 2,
          truncated: query === 'many',
          files: files(query).map((path) => ({
            path,
            deprioritized: path.startsWith('target/') || path.startsWith('ignored/'),
          })),
        },
      })
    }
    if (url.pathname === `/api/works/${work.id}/prompts` && route.request().method() === 'POST') {
      const body = route.request().postDataJSON() as { text?: unknown }
      if (typeof body.text === 'string') promptTexts.push(body.text)
      return route.fulfill({ json: { accepted: true } })
    }
    return route.fulfill({ status: 404 })
  }
  await page.route('**/api/**', async (route) => {
    const url = new URL(route.request().url())
    if (staticResponses.has(url.pathname))
      return route.fulfill({ json: staticResponses.get(url.pathname) })
    if (streamPaths.has(url.pathname))
      return route.fulfill({
        contentType: 'text/event-stream',
        body: 'retry: 3600000\n: heartbeat\n\n',
      })
    if (url.pathname === '/api/works' && route.request().method() === 'GET')
      return route.fulfill({ json: [work] })
    return handleDynamicRoute(url, route)
  })

  await page.goto('/')
  await page.getByRole('link', { name: /Composer fixture work/ }).click()
  const composer = page.getByLabel('Message')
  await expect(composer).toBeEnabled()
  const typeComposer = async (text: string) => {
    await composer.fill('')
    await composer.pressSequentially(text)
  }

  await typeComposer('/')
  const commands = page.getByRole('listbox')
  await expect(commands).toBeVisible()
  await expect(commands.getByRole('option', { name: /\/tiers/ })).toBeVisible()
  await expect(commands.getByText('fixture commands')).toBeVisible()
  await expect(commands.getByRole('option', { name: /\/models/ })).toContainText('<query>')
  await expect(commands.getByRole('option', { name: /\/models/ })).toContainText(
    'Search the harness model catalog',
  )
  await expect(commands).not.toContainText('(alias')
  await expect(commands).not.toContainText('…')

  await typeComposer('/mod')
  await expect(commands.getByRole('option', { name: /\/tiers/ })).toContainText('/model')
  await expect(commands.getByRole('option', { name: /\/models/ })).toBeVisible()
  await typeComposer('/help')
  await commands.getByRole('option', { name: /\/help/ }).click()
  await expect.poll(() => promptTexts.at(-1)).toBe('/help')
  await expect(composer).toHaveValue('')

  await typeComposer('@cst')
  const fileMenu = page.getByRole('listbox')
  await expect(fileMenu.getByRole('option', { name: /core\/src\/alpha_story\.rs/ })).toBeVisible()
  await fileMenu.getByRole('option', { name: /core\/src\/alpha_story\.rs/ }).click()
  await expect(composer).toHaveValue('@core/src/alpha_story.rs ')
  await page.keyboard.type('please')
  await page.getByRole('button', { name: 'Send' }).click()
  await expect.poll(() => promptTexts.at(-1)).toBe('@core/src/alpha_story.rs please')

  await typeComposer('@alpha')
  await expect(fileMenu.getByRole('option', { name: /alpha_rank/ })).toBeVisible()
  await expect(async () => {
    const optionText = await fileMenu.getByRole('option').allTextContents()
    const place = (name: string) => optionText.findIndex((text) => text.includes(name))
    const normal = place('core/src/alpha_rank.rs')
    expect(normal).toBeGreaterThanOrEqual(0)
    expect(place('target/generated/alpha_target.rs')).toBeGreaterThan(normal)
    expect(place('ignored/alpha_ignored.rs')).toBeGreaterThan(normal)
  }).toPass()

  await page.keyboard.press('ArrowDown')
  await expect(fileMenu.getByRole('option', { selected: true })).toContainText('alpha_target.rs')
  await page.keyboard.press('Enter')
  await expect(composer).toHaveValue('@target/generated/alpha_target.rs ')
  await typeComposer('@alpha')
  await fileMenu.getByRole('option', { name: /core\/src\/alpha_rank\.rs/ }).click()
  await expect(composer).toHaveValue('@core/src/alpha_rank.rs ')

  await typeComposer('@many')
  await expect(fileMenu.getByRole('option')).toHaveCount(60)
  for (let row = 1; row < 60; row += 1) await page.keyboard.press('ArrowDown')
  await expect(fileMenu.getByRole('option', { name: 'many/file-59.rs' })).toBeInViewport()
  await expect(fileMenu).toContainText('Only the first 500,000 files are searched')

  await typeComposer('@long')
  const longPath =
    'deeply/nested/directories/for/file/completion/with/a/very/descriptive/long_file_name_target.rs'
  await expect(fileMenu.getByRole('option', { name: new RegExp(longPath) })).toBeVisible()
  await expect(fileMenu).not.toContainText('…')
  await expect(fileMenu).not.toContainText('Only the first')
  await page.keyboard.press('Escape')
  await expect(fileMenu).toBeHidden()
  await expect(composer).toHaveValue('@long')

  await typeComposer('@slow')
  await expect(fileMenu.getByRole('option', { name: /slow\/first\.rs/ })).toBeVisible()
  await expect(fileMenu.getByRole('option', { name: /slow\/found_later\.rs/ })).toBeVisible()
  expect(asked('slow')).toBe(2)

  await typeComposer('@cst')
  await expect(fileMenu.getByRole('option', { name: /core\/src\/alpha_story\.rs/ })).toBeVisible()
  await page.keyboard.press('Tab')
  await expect(composer).toHaveValue('@core/src/alpha_story.rs ')
  expect(fileQueries).toContain('cst')
  expect(fileQueries).toContain('alpha')
  expect(fileQueries).toContain('long')
})
