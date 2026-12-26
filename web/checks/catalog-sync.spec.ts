import { expect, test } from '@playwright/test'

import { chooseFromAccountMenu } from './support/actions'
import { eventStream, mockApi } from './support/api'
import { expectNothingStored } from './support/pageChecks'

test('synchronizes catalog invalidations across tabs without stream metadata', async ({
  context,
}) => {
  const project = {
    id: '6cf13a75-b566-4af7-9e79-4ab6147fc6ca',
    title: 'Fixture project',
    instructions: '',
    created_at_ms: 1,
  }
  const chat = {
    id: '3dce6441-f26e-49ec-a4f2-a492ef971ced',
    title: 'Fixture chat',
    project_id: null,
    created_at_ms: 2,
  }
  const projects: Array<Record<string, unknown>> = [project]
  const chats: Array<Record<string, unknown>> = [chat]
  let streamRequests = 0
  let catalogReads = 0
  let signedIn = true
  const streamBodies: string[] = []
  let resolveGate: () => void = () => {}
  let gate = new Promise<void>((resolve) => {
    resolveGate = resolve
  })
  const releaseStreams = () => {
    const release = resolveGate
    gate = new Promise<void>((resolve) => {
      resolveGate = resolve
    })
    release()
  }
  const fulfillCatalogStream = async (route: import('@playwright/test').Route) => {
    streamRequests += 1
    if (!signedIn) return route.fulfill({ status: 401 })
    await gate
    if (!signedIn) return route.fulfill({ contentType: 'text/event-stream', body: '' })
    const body = 'retry: 1000\nevent: catalog_changed\ndata: {}\n\n'
    streamBodies.push(body)
    return route.fulfill({ contentType: 'text/event-stream', body })
  }
  const fulfillProjectsPost = (
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    const body = request.postDataJSON()
    const record = {
      id: 'aa14c3f2-0000-4000-8000-9c9f5c6c0001',
      title: String(body.title).trim(),
      instructions: String(body.instructions ?? ''),
      created_at_ms: 10 + projects.length,
    }
    projects.push(record)
    releaseStreams()
    return route.fulfill({ status: 201, json: record })
  }
  const handleCatalogRoute = (
    url: URL,
    method: string,
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    if (url.pathname === '/api/cloud/projects' && method === 'GET') {
      catalogReads += 1
      return route.fulfill({ json: projects })
    }
    if (url.pathname === '/api/cloud/chats' && method === 'GET')
      return route.fulfill({ json: chats })
    if (url.pathname === '/api/cloud/projects' && method === 'POST')
      return fulfillProjectsPost(route, request)
    if (url.pathname === '/api/cloud/catalog/changes' && method === 'GET')
      return fulfillCatalogStream(route)
    return route.fulfill({ status: 404 })
  }
  const handleRoute = (
    url: URL,
    method: string,
    route: import('@playwright/test').Route,
    request: import('@playwright/test').Request,
  ) => {
    if (url.pathname === '/api/auth/session')
      return route.fulfill(signedIn ? { json: { email: 'reader@example.test' } } : { status: 401 })
    if (url.pathname === '/api/auth/logout' && method === 'POST') {
      signedIn = false
      releaseStreams()
      return route.fulfill({ status: 204 })
    }
    return handleCatalogRoute(url, method, route, request)
  }
  await context.route('**/api/**', async (route) => {
    const request = route.request()
    expect(await request.headerValue('authorization')).toBeNull()
    return handleRoute(new URL(request.url()), request.method(), route, request)
  })

  const pageA = await context.newPage()
  const pageB = await context.newPage()
  await pageA.goto('/#/projects')
  await pageB.goto('/#/projects')
  await expect(pageA.getByRole('link', { name: /Fixture project/ })).toBeVisible()
  await expect(pageB.getByRole('link', { name: /Fixture project/ })).toBeVisible()
  await expect.poll(() => streamRequests, { timeout: 10000 }).toBeGreaterThanOrEqual(2)

  await pageA.getByRole('button', { name: 'New project', exact: true }).click()
  await pageA.getByLabel('Name').fill('Cross-tab project')
  const readsBefore = catalogReads
  await pageA.getByRole('button', { name: 'Create project', exact: true }).click()

  await expect(pageB.getByRole('link', { name: /Cross-tab project/ })).toBeVisible()
  await expect(pageA.getByRole('heading', { name: 'Cross-tab project' })).toBeVisible()
  await pageA
    .getByRole('navigation', { name: 'Pages' })
    .getByRole('link', { name: 'Projects', exact: true })
    .click()
  await expect(pageA.getByRole('link', { name: /Cross-tab project/ })).toBeVisible()
  expect(catalogReads).toBeGreaterThan(readsBefore)
  expect(streamBodies.length).toBeGreaterThanOrEqual(1)
  for (const body of streamBodies) {
    expect(body).not.toContain('Cross-tab project')
    expect(body).toBe('retry: 1000\nevent: catalog_changed\ndata: {}\n\n')
  }

  await expect.poll(() => streamRequests, { timeout: 10000 }).toBeGreaterThanOrEqual(4)
  projects.push({
    id: 'aa14c3f2-0000-4000-8000-9c9f5c6c0002',
    title: 'External project',
    instructions: '',
    created_at_ms: 99,
  })
  releaseStreams()
  await expect(pageB.getByRole('link', { name: /External project/ })).toBeVisible()
  await expect(pageA.getByRole('link', { name: /External project/ })).toBeVisible()

  await chooseFromAccountMenu(pageA, 'Sign out')
  await expect(pageA.getByLabel('Email address')).toBeVisible()
  await expect(pageB.getByLabel('Email address')).toBeVisible()
  await expectNothingStored(pageA)
})

test('the lists follow again after the server refused their streams', async ({ page }) => {
  const chat = (id: string, title: string) => ({ id, title, project_id: null, created_at_ms: 1 })
  const chats = [chat('3dce6441-f26e-49ec-a4f2-a492ef971ced', 'Known chat')]
  const works: Record<string, unknown>[] = []
  const asked = new Map<string, number>()
  await page.clock.install()
  await mockApi(page, (url, route) => {
    if (url.pathname === '/api/cloud/chats') return route.fulfill({ json: chats })
    if (url.pathname === '/api/works') return route.fulfill({ json: works })
    if (!url.pathname.endsWith('/changes')) return undefined
    const times = (asked.get(url.pathname) ?? 0) + 1
    asked.set(url.pathname, times)
    return route.fulfill(times === 1 ? { status: 503 } : eventStream())
  })
  await page.goto('/')
  await expect(page.getByRole('link', { name: 'Known chat' })).toBeVisible()
  await expect.poll(() => asked.size).toBe(2)
  chats.push(chat('3dce6441-f26e-49ec-a4f2-a492ef971cee', 'Later chat'))
  works.push({
    id: '3dce6441-f26e-49ec-a4f2-a492ef971cef',
    title: 'Later session',
    harness: 'fixture',
    cwd: '/work',
    origin: 'local',
    active: true,
    created_at_ms: 2,
  })
  await page.clock.runFor(2500)
  await expect(page.getByRole('link', { name: 'Later chat' })).toBeVisible()
  await expect(page.getByRole('link', { name: /Later session/ })).toBeVisible()
})
