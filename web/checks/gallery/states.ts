import type { Page } from '@playwright/test'

import { openDetails } from '../support/actions'
import { type DesktopState, openDesktopPage } from './desktopPage'
import { type HostedState, openHostedPage } from './hostedPage'
import { type LauncherState, openLauncherPage } from './launcherPage'
import {
  addKeyForAnthropic,
  addOwnCommand,
  choose,
  chooseLargeFile,
  connectToServer,
  enterRemotePassword,
  enterWrongPassword,
  harnessesChecked,
  inTurn,
  isPhone,
  nothing,
  openFile,
  openFileSlowly,
  openMenu,
  openModels,
  openPreview,
  openProjectModels,
  openSteps,
  openTitleMenu,
  openWorker,
  openWorkerMenu,
  type Prepare,
  press,
  quoteOfAnswer,
  refuseRemoteControl,
  search,
  searchModels,
  showSidebar,
  threeTiers,
  typeMessage,
  writeAnswer,
} from './pageSteps'
import { CHAT_IDS, PROJECTS, SECRET_ID, WORK_IDS } from './samples/catalog'
import { LOST_ATTEMPT, RUNNING_ATTEMPT, temporaryConversation } from './samples/conversations'
import { RESEARCH_SESSION, SESSION_IDS } from './samples/desktop'
import { RESEARCH_ATTEMPT, type ResearchEnding, reportAddress } from './samples/research'

export type GalleryState = { name: string; open: (page: Page) => Promise<void> }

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

const launcher = (
  name: string,
  prepare: Prepare = nothing,
  state: LauncherState = {},
): GalleryState => ({
  name: `launcher${name}`,
  open: async (page) => {
    await openLauncherPage(page, state)
    await prepare(page)
  },
})

const chat = (id: string) => `#/chat/${id}`
const session = (id: string) => `#/session/${id}`

const HOSTED: GalleryState[] = [
  hosted('sign-in', '#/', nothing, { signedIn: false }),
  hosted('sign-in-wrong-password', '#/', enterWrongPassword, { signedIn: false }),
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
  hosted('project-file', `#/project/${PROJECTS[0].id}`, openFile(/\.md$/)),
  hosted('project-table', `#/project/${PROJECTS[0].id}`, openFile('station-codes.csv')),
  hosted('project-file-loading', `#/project/${PROJECTS[0].id}`, openFileSlowly),
  hosted('project-file-large', `#/project/${PROJECTS[0].id}`, chooseLargeFile),
  hosted('project-models', `#/project/${PROJECTS[0].id}`, openProjectModels),
  hosted('sessions', '#/sessions'),
  hosted('sessions-empty', '#/sessions', nothing, { empty: true }),
  hosted('session-missing', session('99999999-0000-4000-8000-000000000099')),
  hosted('chat-missing', chat('99999999-0000-4000-8000-000000000098')),
  hosted('session-error', session(WORK_IDS.running), nothing, { catalogFails: true }),
  hosted('sessions-error', '#/sessions', nothing, { catalogFails: true }),
  hosted('projects-error', '#/projects', nothing, { catalogFails: true }),
  hosted('settings', '#/settings'),
  hosted('settings-general', '#/settings/general'),
  hosted('settings-account', '#/settings/account'),
  hosted('password-change', '#/settings/account', press('Change password')),
  hosted('settings-people', '#/settings/people', nothing, { admin: true }),
  hosted('settings-log', '#/settings/log', nothing, { admin: true }),
  hosted('settings-server', '#/settings/server', nothing, { admin: true }),
  hosted('limits-change', '#/settings/server', press('Change limits'), { admin: true }),
  hosted('settings-my-models', '#/settings/my-models'),
  hosted('settings-shared-models', '#/settings/shared-models', nothing, { admin: true }),
  hosted('key-provider', '#/settings/shared-models', press('Add key'), { admin: true }),
  hosted('key-add', '#/settings/shared-models', addKeyForAnthropic, { admin: true }),
  hosted(
    'provider-own',
    '#/settings/my-models',
    inTurn(press('Add key'), press('Another provider')),
  ),
  hosted('web-search-add', '#/settings/shared-models', press('Add a web search'), { admin: true }),
  hosted(
    'web-search-address',
    '#/settings/shared-models',
    inTurn(press('Add a web search'), press('SearXNG')),
    { admin: true },
  ),
  hosted('models-choose', '#/settings/my-models', press('Choose models of lh')),
  hosted(
    'models-found',
    '#/settings/my-models',
    inTurn(press('Choose models of lh'), async (page) => {
      await page.getByRole('searchbox').fill('openrouter/*:free')
    }),
  ),
  hosted('subscription-code', '#/settings/my-models', press('Sign in to Google')),
  hosted(
    'subscription-device',
    '#/settings/my-models',
    inTurn(press('More for ChatGPT'), async (page) => {
      await page.getByRole('menuitem', { name: 'Sign in again' }).click()
    }),
  ),
  hosted('person-add', '#/settings/people', press('Add person'), { admin: true }),
  hosted('person-options', '#/settings/people', press('Options for ada'), {
    admin: true,
  }),
  hosted('chat', chat(CHAT_IDS.repair)),
  hosted('chat-menu', chat(CHAT_IDS.repair), openTitleMenu),
  hosted('chat-delete', chat(CHAT_IDS.repair), inTurn(openTitleMenu, choose('Delete chat'))),
  hosted('chat-failed', chat(CHAT_IDS.failed)),
  hosted('chat-reply', chat(CHAT_IDS.repair), nothing, { attempt: RUNNING_ATTEMPT }),
  hosted('chat-research', chat(CHAT_IDS.repair), nothing, { attempt: RESEARCH_ATTEMPT }),
  hosted('chat-research-waiting', chat(CHAT_IDS.repair), nothing, {
    attempt: { ...RESEARCH_ATTEMPT, status: 'waiting', events: [] },
  }),
  hosted('chat-message-lost', chat(CHAT_IDS.repair), nothing, { attempt: LOST_ATTEMPT }),
  hosted('chat-details', chat(CHAT_IDS.repair), async (page) => {
    await openDetails(page)
  }),
  hosted('chat-artifact', chat(CHAT_IDS.artifact)),
  hosted('chat-preview', chat(CHAT_IDS.artifact), openPreview('Preview')),
  hosted('chat-source', chat(CHAT_IDS.artifact), openPreview('Source')),
  hosted('chat-preview-diagram', chat(CHAT_IDS.artifact), openPreview('Preview', 'Mermaid')),
  hosted('chat-preview-table', chat(CHAT_IDS.artifact), openPreview('Preview', 'CSV table')),
  hosted('chat-preview-note', chat(CHAT_IDS.artifact), openPreview('Preview', 'Markdown')),
  hosted('chat-preview-data', chat(CHAT_IDS.artifact), openPreview('Preview', 'JSON')),
  hosted('changes', session(WORK_IDS.changed), press(/^Changes/)),
  ...Object.entries(WORK_IDS).map(([name, id]) => hosted(`session-${name}`, session(id))),
]

const DESKTOP: GalleryState[] = [
  launcher(''),
  launcher('-first', nothing, { nothingRecent: true }),
  launcher('-many', nothing, { manyRecent: true }),
  launcher('-problem', press('orders'), { fails: true }),
  launcher('-server', connectToServer, { fails: true }),
  launcher('-data', openMenu(/^Data/)),
  desktop('new-session'),
  desktop('new-session-models-search', '#/', searchModels('gp')),
  desktop('new-session-models', '#/', openModels),
  desktop('new-session-folder', '#/', openMenu(/^Folder/)),
  desktop('first-start', '#/', nothing, { noHarness: true, noSessions: true }),
  desktop('no-sessions', '#/', nothing, { noSessions: true }),
  desktop('host-error', '#/', nothing, { hostFails: true }),
  desktop('session-host-error', session(SESSION_IDS.repair), nothing, { hostFails: true }),
  desktop('sidebar', '#/', showSidebar),
  desktop('search', '#/', search('')),
  desktop('sessions', '#/sessions'),
  desktop('conversation', session(SESSION_IDS.repair)),
  desktop('steps', session(SESSION_IDS.repair), openSteps),
  desktop('long-code', session(SESSION_IDS.longCode)),
  desktop('thinking', session(SESSION_IDS.thinking)),
  desktop('writing', '#/sessions', writeAnswer),
  desktop('running', session(SESSION_IDS.running)),
  desktop('commands', session(SESSION_IDS.repair), typeMessage('/')),
  desktop('files', session(SESSION_IDS.repair), typeMessage('Look at @')),
  desktop('add', session(SESSION_IDS.repair), openMenu(/^Add$/)),
  desktop('modes', session(SESSION_IDS.repair), openMenu(/^Approval/)),
  desktop('approval', session(SESSION_IDS.approval)),
  desktop('several-approvals', session(SESSION_IDS.several)),
  desktop('workers', session(SESSION_IDS.workers)),
  desktop('details', session(SESSION_IDS.workers), async (page) => {
    await openDetails(page)
  }),
  desktop('worker', session(SESSION_IDS.workers), openWorker('parser')),
  desktop('worker-queued', session(SESSION_IDS.workers), openWorker('documentation')),
  desktop('worker-failed', session(SESSION_IDS.workers), openWorker('old-backups')),
  desktop(
    'worker-list',
    session(SESSION_IDS.workers),
    inTurn(openWorker('parser'), openWorkerMenu),
  ),
  desktop('changes', session(SESSION_IDS.repair), press(/^Changes/)),
  desktop('reply', session(SESSION_IDS.repair), quoteOfAnswer),
  desktop('question', session(SESSION_IDS.question)),
  desktop('failed', session(SESSION_IDS.failed)),
  desktop('remote-control', session(SESSION_IDS.repair), press(/^Remote control/), {
    newServer: true,
  }),
  desktop('remote-control-sign-in', session(SESSION_IDS.repair), enterRemotePassword),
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
  desktop('settings-general', '#/settings/general'),
  desktop('harnesses', '#/settings/harnesses', harnessesChecked),
  desktop('harnesses-states', '#/settings/harnesses', harnessesChecked, { moreHarnesses: true }),
  desktop('harness-add', '#/settings/harnesses', press('Add harness')),
  desktop(
    'harness-package',
    '#/settings/harnesses',
    inTurn(press('Add harness'), press('Add Goose')),
  ),
  desktop('harness-command', '#/settings/harnesses', addOwnCommand),
  desktop('harness-sign-in', '#/settings/harnesses', inTurn(harnessesChecked, press('Sign in'))),
  desktop('tiers', '#/settings/tiers'),
  desktop('tiers-three', '#/settings/tiers', threeTiers),
  desktop('models', '#/settings/models'),
  desktop('remote-setting', '#/settings/remote'),
  desktop('remote-setting-empty', '#/settings/remote', nothing, { newServer: true }),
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
    if (name === 'Sources' && isPhone(page)) {
      await openMenu('More')(page)
      await page.getByRole('menuitem', { name }).click()
      return
    }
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
  report('report-menu', async (page) => {
    if (isPhone(page)) await openMenu('More')(page)
  }),
]

export const GALLERY_STATES: GalleryState[] = [...HOSTED, ...DESKTOP, ...RESEARCH]
