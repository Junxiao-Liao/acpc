import { expect, test } from '@playwright/test'

import { mockApi } from '../../support/api'

const PROJECT_ID = '66666666-6666-4666-8666-666666666666'
const PAGE_LENGTH = 50

test('projects and chats load one more page only when asked', async ({ page }) => {
  const chats = Array.from({ length: PAGE_LENGTH }, (_, index) => ({
    id: `70000000-0000-4000-8000-${String(index).padStart(12, '0')}`,
    title: `Visible chat ${index}`,
    project_id: null,
    created_at_ms: 200 - index,
  }))
  const projectChat = {
    id: '77777777-7777-4777-8777-777777777777',
    title: 'Project-only chat',
    project_id: PROJECT_ID,
    created_at_ms: 99,
  }
  const projects = Array.from({ length: PAGE_LENGTH }, (_, index) => ({
    id: index === 0 ? PROJECT_ID : `55555555-0000-4000-8000-${String(index).padStart(12, '0')}`,
    title: index === 0 ? 'Paged project' : `Older project ${index}`,
    instructions: '',
    created_at_ms: 100 - index,
  }))
  const chatPages: Array<string | null> = []
  const projectPages: Array<string | null> = []
  let projectChatReads = 0
  await mockApi(page, (url, route) => {
    const before = url.searchParams.get('before')
    if (url.pathname === '/api/cloud/projects') {
      projectPages.push(before)
      return route.fulfill({ json: before === null ? projects : [] })
    }
    if (url.pathname !== '/api/cloud/chats') return undefined
    if (url.searchParams.get('project_id') === PROJECT_ID) {
      projectChatReads += 1
      return route.fulfill({ json: [projectChat] })
    }
    chatPages.push(before)
    return route.fulfill({ json: before === null ? chats : [] })
  })

  await page.goto('/#/projects')
  const readPages = projectPages.length
  await page.getByRole('button', { name: 'Older projects' }).click()
  await expect.poll(() => projectPages.length).toBeGreaterThan(readPages)
  expect(projectPages.filter((before) => before !== null)).toEqual([expect.stringMatching(/^51:/)])

  expect(projectChatReads).toBe(0)
  await page.getByRole('link', { name: /Paged project/ }).click()
  const projectChats = page.getByRole('region', { name: 'Chats' })
  await expect(projectChats.getByRole('link', { name: /Project-only chat/ })).toBeVisible()
  expect(projectChatReads).toBeGreaterThan(0)

  expect(chatPages.filter((before) => before !== null)).toEqual([])
  await page
    .getByRole('navigation', { name: 'Conversations' })
    .getByRole('button', { name: 'Older conversations' })
    .click()
  await expect
    .poll(() => chatPages.filter((before) => before !== null))
    .toEqual([expect.stringMatching(/^151:/)])
})
