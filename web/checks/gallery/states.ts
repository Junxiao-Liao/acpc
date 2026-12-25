import type { Page } from '@playwright/test'

import { openDetails } from '../support/actions'
import { openWorkerRows } from '../support/workers'
import { type DesktopState, openDesktopPage } from './desktopPage'
import { type HostedState, openHostedPage } from './hostedPage'
import { CHAT_IDS, PROJECTS, SECRET_ID, WORK_IDS } from './samples/catalog'
import { temporaryConversation } from './samples/conversations'
import { RESEARCH_SESSION, SESSION_IDS } from './samples/desktop'
import { type ResearchEnding, reportAddress } from './samples/research'

export type GalleryState = { name: string; open: (page: Page) => Promise<void> }

type Prepare = (page: Page) => Promise<void>

const nothing: Prepare = async () => {}

const hosted = (
  name: string,
  address = '#/',
  prepare: Prepare = nothing,
  state: HostedState = {},
): GalleryState => ({
  name: `hosted-${name}`,
  open: async (page) => {
    await openHostedPage(page, state, `/${address}`)
    await page.waitForLoadState('networkidle')
    await prepare(page)
  },
})

const desktop = (
  name: string,
  address = '#/',
  prepare: Prepare = nothing,
  state: DesktopState = {},
): GalleryState => ({
  name: `desktop-${name}`,
  open: async (page) => {
    await openDesktopPage(page, state, address)
    await page.waitForLoadState('networkidle')
    await prepare(page)
  },
})

const isPhone = (page: Page) => (page.viewportSize()?.width ?? 0) < 768

const showSidebar: Prepare = async (page) => {
  if (isPhone(page)) await page.getByRole('button', { name: 'Open navigation' }).click()
  await page.getByRole('complementary', { name: 'Sidebar' }).waitFor()
}

const press =
  (name: string | RegExp): Prepare =>
  (page) =>
    page.getByRole('button', { name }).first().click()

const openMenu =
  (name: string | RegExp): Prepare =>
  async (page) => {
    await press(name)(page)
    await page.getByRole('menu').waitFor()
  }

const openModels: Prepare = async (page) => {
  await press(/^Model/)(page)
  await page.getByPlaceholder('Search models').waitFor()
}

const inTurn =
  (...steps: Prepare[]): Prepare =>
  async (page) => {
    for (const step of steps) await step(page)
  }

const search =
  (text: string): Prepare =>
  async (page) => {
    await page.keyboard.press('Control+k')
    await page.getByRole('dialog').getByRole('combobox').fill(text)
  }

const enterEmail: Prepare = async (page) => {
  await page.getByLabel('Email address').fill('reader@example.test')
  await page.getByRole('button', { name: 'Send code' }).click()
  await page.getByLabel('Verification code').fill('418')
}

const enterWrongCode: Prepare = async (page) => {
  await enterEmail(page)
  await page.getByLabel('Verification code').fill('418207')
  await page.getByRole('button', { name: 'Continue' }).click()
  await page.getByRole('alert').waitFor()
}

const openTitleMenu: Prepare = async (page) => {
  await page.getByRole('heading', { level: 1 }).getByRole('button').click()
  await page.getByRole('menu').waitFor()
}

const openWorker =
  (name: string): Prepare =>
  async (page) => {
    const rows = await openWorkerRows(page)
    await rows.filter({ hasText: name }).first().getByRole('button').click()
    await page.getByRole('list', { name: 'Conversation of the worker' }).waitFor()
  }

const openWorkerMenu: Prepare = async (page) => {
  await page.getByRole('heading', { name: 'parser', exact: true }).getByRole('button').click()
  await page.getByRole('menu').waitFor()
}

const openPreview =
  (tab: 'Preview' | 'Source'): Prepare =>
  async (page) => {
    await press('Preview HTML')(page)
    await page.getByRole('tab', { name: tab }).click()
  }

const openSteps: Prepare = async (page) => {
  const groups = page.getByRole('list', { name: 'Transcript' })
  await groups.getByRole('button', { name: 'Ran 2 commands, edited 1 file' }).click()
  await groups.getByRole('button', { name: /^Edited/ }).click()
  await groups
    .getByRole('button', { name: /^Ran cargo test/ })
    .first()
    .click()
}

const typeMessage =
  (text: string): Prepare =>
  (page) =>
    page.getByLabel('Message').pressSequentially(text)

const openProjectModels: Prepare = async (page) => {
  await page.getByRole('combobox', { name: 'Model', exact: true }).click()
  await page.getByRole('option').first().waitFor()
}

const refuseRemoteControl: Prepare = async (page) => {
  await press(/^Remote control/)(page)
  await page.getByRole('button', { name: 'Connect' }).click()
  await page.getByText('The server does not accept this token.').waitFor()
}

const chat = (id: string) => `#/chat/${id}`
const session = (id: string) => `#/session/${id}`

const HOSTED: GalleryState[] = [
  hosted('sign-in', '#/', nothing, { signedIn: false }),
  hosted('sign-in-code', '#/', enterEmail, { signedIn: false }),
  hosted('sign-in-wrong-code', '#/', enterWrongCode, { signedIn: false }),
  hosted('new-chat'),
  hosted('new-chat-empty', '#/', showSidebar, { empty: true }),
  hosted('new-chat-models', '#/', openModels),
  hosted('new-chat-project', '#/', openMenu(/^Project/)),
  hosted('catalog-error', '#/', nothing, { catalogFails: true }),
  hosted('sidebar', '#/', showSidebar),
  hosted('account-menu', '#/', inTurn(showSidebar, openMenu(/^Account/))),
  hosted('search', '#/', search('')),
  hosted('search-results', '#/', search('import')),
  hosted('temporary-chat', `#/temporary/${SECRET_ID}`),
  hosted('temporary-chat-answered', `#/temporary/${SECRET_ID}`, nothing, {
    secret: temporaryConversation(SECRET_ID),
  }),
  hosted('projects', '#/projects'),
  hosted('projects-empty', '#/projects', nothing, { empty: true }),
  hosted('new-project', '#/projects', press('New project')),
  hosted('project', `#/project/${PROJECTS[0].id}`),
  hosted('project-models', `#/project/${PROJECTS[0].id}`, openProjectModels),
  hosted('sessions', '#/sessions'),
  hosted('sessions-empty', '#/sessions', nothing, { empty: true }),
  hosted('session-missing', session('99999999-0000-4000-8000-000000000099')),
  hosted('settings', '#/settings'),
  hosted('settings-notifications', '#/settings/notifications'),
  hosted('settings-account', '#/settings/account'),
  hosted('chat', chat(CHAT_IDS.repair)),
  hosted('chat-menu', chat(CHAT_IDS.repair), openTitleMenu),
  hosted('chat-failed', chat(CHAT_IDS.failed)),
  hosted('chat-details', chat(CHAT_IDS.repair), async (page) => {
    await openDetails(page)
  }),
  hosted('chat-artifact', chat(CHAT_IDS.artifact)),
  hosted('chat-preview', chat(CHAT_IDS.artifact), openPreview('Preview')),
  hosted('chat-source', chat(CHAT_IDS.artifact), openPreview('Source')),
  hosted('changes', session(WORK_IDS.changed), press(/^Changes/)),
  ...Object.entries(WORK_IDS).map(([name, id]) => hosted(`session-${name}`, session(id))),
]

const DESKTOP: GalleryState[] = [
  desktop('new-session'),
  desktop('new-session-models', '#/', openModels),
  desktop('new-session-folder', '#/', openMenu(/^Folder/)),
  desktop('first-start', '#/', nothing, { noHarness: true, noSessions: true }),
  desktop('no-sessions', '#/', nothing, { noSessions: true }),
  desktop('host-error', '#/', nothing, { hostFails: true }),
  desktop('sidebar', '#/', showSidebar),
  desktop('search', '#/', search('')),
  desktop('sessions', '#/sessions'),
  desktop('conversation', session(SESSION_IDS.repair)),
  desktop('steps', session(SESSION_IDS.repair), openSteps),
  desktop('long-code', session(SESSION_IDS.longCode)),
  desktop('thinking', session(SESSION_IDS.thinking)),
  desktop('running', session(SESSION_IDS.running)),
  desktop('commands', session(SESSION_IDS.repair), typeMessage('/')),
  desktop('files', session(SESSION_IDS.repair), typeMessage('Look at @')),
  desktop('add', session(SESSION_IDS.repair), openMenu(/^Add$/)),
  desktop('modes', session(SESSION_IDS.repair), openMenu(/^Approval/)),
  desktop('approval', session(SESSION_IDS.approval)),
  desktop('several-approvals', session(SESSION_IDS.several)),
  desktop('workers', session(SESSION_IDS.workers)),
  desktop('worker', session(SESSION_IDS.workers), openWorker('parser')),
  desktop('worker-queued', session(SESSION_IDS.workers), openWorker('documentation')),
  desktop('worker-failed', session(SESSION_IDS.workers), openWorker('old-backups')),
  desktop(
    'worker-list',
    session(SESSION_IDS.workers),
    inTurn(openWorker('parser'), openWorkerMenu),
  ),
  desktop('changes', session(SESSION_IDS.repair), press(/^Changes/)),
  desktop('question', session(SESSION_IDS.question)),
  desktop('failed', session(SESSION_IDS.failed)),
  desktop('remote-control', session(SESSION_IDS.repair), press(/^Remote control/)),
  desktop('remote-control-refused', session(SESSION_IDS.repair), refuseRemoteControl),
  desktop('remote-control-on', session(SESSION_IDS.repair), press(/^Remote control/), {
    remote: 'on',
  }),
  desktop('remote-control-reconnecting', session(SESSION_IDS.repair), nothing, {
    remote: 'reconnecting',
  }),
  desktop('remote-control-stopped', session(SESSION_IDS.repair), press(/^Remote control/), {
    remote: 'refused',
  }),
  desktop('settings', '#/settings'),
  desktop('harnesses', '#/settings/harnesses'),
  desktop('tiers', '#/settings/tiers'),
  desktop('models', '#/settings/models'),
]

const research = (
  name: string,
  ending: ResearchEnding,
  prepare: Prepare = nothing,
  address = session(RESEARCH_SESSION),
) => desktop(`research-${name}`, address, prepare, { research: ending })

const reportIsOpen: Prepare = (page) =>
  page.getByRole('dialog').getByRole('heading', { level: 1 }).waitFor()

const report = (name: string, prepare: Prepare = nothing, ending: ResearchEnding = 'finished') =>
  research(name, ending, inTurn(reportIsOpen, prepare), reportAddress(RESEARCH_SESSION))

const startResearch: Prepare = inTurn(openMenu(/^Add$/), async (page) => {
  await page.getByRole('menuitem', { name: 'Deep research' }).click()
})

const openResearchPanel =
  (tab: 'Activity' | 'Sources'): Prepare =>
  async (page) => {
    await press(/source/)(page)
    await page.getByRole('tab', { name: tab }).click()
  }

const showCitation: Prepare = async (page) => {
  const mark = page.getByRole('button', { name: /^Source 5/ })
  if (isPhone(page)) {
    await mark.tap()
    return
  }
  await mark.scrollIntoViewIfNeeded()
  await mark.focus()
  await page.keyboard.press('Shift+Tab')
  await page.keyboard.press('Tab')
  await page.getByText('The passage does not say this').first().waitFor()
}

const openSheet =
  (name: 'Contents' | 'Sources'): Prepare =>
  async (page) => {
    const button = page.getByRole('button', { name, exact: true })
    if ((await button.count()) > 0) await button.click()
  }

const RESEARCH: GalleryState[] = [
  desktop('research-start', '#/', startResearch),
  desktop('research-depth', '#/', inTurn(startResearch, openMenu(/^Depth/))),
  research('planning', 'planning'),
  research('asking', 'asking'),
  research('running', 'running'),
  research('added', 'added'),
  research('checking', 'checking'),
  research('finished', 'finished'),
  research('unchecked', 'unchecked'),
  research('uncited', 'uncited'),
  research('time-limit', 'timeLimit'),
  research('stopped', 'stopped'),
  research('no-web-access', 'noWebAccess'),
  research('failed', 'failed'),
  research('activity', 'finished', openResearchPanel('Activity')),
  research('sources', 'finished', openResearchPanel('Sources')),
  report('report'),
  report('report-unchecked', nothing, 'unchecked'),
  report('report-citation', showCitation),
  report('report-contents', openSheet('Contents')),
  report('report-sources', openSheet('Sources')),
]

export const GALLERY_STATES: GalleryState[] = [...HOSTED, ...DESKTOP, ...RESEARCH]
