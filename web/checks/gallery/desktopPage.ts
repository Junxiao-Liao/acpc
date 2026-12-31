import type { Page } from '@playwright/test'

import { controlsOf, DECISION_ID, QUESTION_ID, SAMPLE_NOW } from './samples/catalog'
import {
  failedConversation,
  longCodeConversation,
  repairConversation,
  runningConversation,
  thinkingConversation,
} from './samples/conversations'
import {
  approvalConversation,
  questionConversation,
  questionForm,
  severalApprovals,
} from './samples/decisions'
import {
  HARNESSES,
  MORE_HARNESSES,
  PROBES,
  REGISTRY,
  RESEARCH_SESSION,
  researchSession,
  SESSION_IDS,
  SESSIONS,
  SETTINGS,
  SWARM_SESSION,
  swarmSession,
  TIER_SETUP,
} from './samples/desktop'
import type { SampleEvent } from './samples/eventLog'
import { type ResearchEnding, researchConversation } from './samples/research'
import { SWARM_POSTS, swarmBoard, swarmConversation } from './samples/swarm'
import { workerConversation } from './samples/workers'

export const DESKTOP_PAGE = 'http://localhost:4174/desktop-local.html'

type Card = { decision_id: string }

export type DesktopState = {
  noHarness?: boolean
  moreHarnesses?: boolean
  noSessions?: boolean
  hostFails?: boolean
  research?: ResearchEnding
  swarm?: boolean
  solo?: boolean
  remote?: 'on' | 'reconnecting' | 'refused'
  newServer?: boolean
}

export const REMOTE_ADDRESS = 'https://acpc.example.com'

const RESEARCH_SECONDS = 192
const BEFORE_RESEARCH = 4
const STILL_RUNNING: readonly (ResearchEnding | undefined)[] = [
  'planning',
  'asking',
  'running',
  'added',
  'checking',
]

const CONVERSATIONS = {
  [SESSION_IDS.repair]: repairConversation(SESSION_IDS.repair),
  [SESSION_IDS.running]: runningConversation(SESSION_IDS.running),
  [SESSION_IDS.approval]: approvalConversation(SESSION_IDS.approval, DECISION_ID),
  [SESSION_IDS.workers]: workerConversation(SESSION_IDS.workers),
  [SESSION_IDS.question]: questionConversation(SESSION_IDS.question, QUESTION_ID),
  [SESSION_IDS.failed]: failedConversation(SESSION_IDS.failed),
  [SESSION_IDS.several]: severalApprovals(SESSION_IDS.several),
  [SESSION_IDS.longCode]: longCodeConversation(SESSION_IDS.longCode),
  [SWARM_SESSION]: swarmConversation(SWARM_SESSION),
  [SESSION_IDS.thinking]: thinkingConversation(SESSION_IDS.thinking),
}

const REQUESTS: Record<string, string> = {
  permission_requested: 'permission',
  elicitation_requested: 'form',
}

const openDecisions = (conversations: Record<string, readonly SampleEvent[]>) =>
  Object.fromEntries(
    Object.entries(conversations).map(([id, events]) => {
      const answered = new Set(events.map((event) => event.decision_id))
      return [
        id,
        events
          .filter(({ kind, card }) => kind in REQUESTS && !answered.has((card as Card).decision_id))
          .map(({ kind, card }) => ({ type: REQUESTS[kind], card })),
      ]
    }),
  )

const ATTENTION = [
  { type: 'permission', kind: 'local', id: SESSION_IDS.approval, decision_id: DECISION_ID },
  { type: 'form', kind: 'local', id: SESSION_IDS.question, decision_id: QUESTION_ID },
]

const researchEvents = ({ research }: DesktopState) =>
  research === undefined ? [] : researchConversation(RESEARCH_SESSION, research)

function shownHarnesses({ noHarness, moreHarnesses }: DesktopState) {
  if (noHarness === true) return []
  return moreHarnesses === true ? MORE_HARNESSES : HARNESSES
}

function samples(state: DesktopState) {
  const research = researchEvents(state)
  const loaded = STILL_RUNNING.includes(state.research) ? BEFORE_RESEARCH : research.length
  const shown = [
    ...(research.length === 0 ? [] : [researchSession]),
    ...(state.swarm === true ? [swarmSession] : []),
    ...SESSIONS,
  ]
  return {
    live: research.slice(loaded),
    boards: { [SWARM_SESSION]: { list: [swarmBoard], posts: SWARM_POSTS } },
    hostFails: state.hostFails === true,
    conversations: { ...CONVERSATIONS, [RESEARCH_SESSION]: research.slice(0, loaded) },
    decisions: openDecisions({ ...CONVERSATIONS, [RESEARCH_SESSION]: research }),
    remote: state.remote === undefined ? null : { state: state.remote, address: REMOTE_ADDRESS },
    account:
      state.newServer === true
        ? null
        : { address: REMOTE_ADDRESS, name: 'reader', hasToken: false },
    probes: PROBES,
    controls: Object.fromEntries(shown.map(({ id, harness }) => [id, controlsOf(harness)])),
    lists: {
      harnesses: shownHarnesses(state),
      registryCatalog: REGISTRY,
      settings: state.solo === true ? { ...SETTINGS, tier_mode: 'solo' } : SETTINGS,
      tierSetup: { setup: TIER_SETUP, revision: 'first' },
      sessions: state.noSessions === true ? [] : shown,
      attention: state.noSessions === true ? [] : ATTENTION,
      searchFiles: { files: [{ path: 'import/stations.rs' }, { path: 'import/compare.rs' }] },
      skills: [{ name: 'release', description: 'Prepare a release' }],
      form: questionForm(QUESTION_ID),
    } as Record<string, unknown>,
  }
}

export async function openDesktopPage(page: Page, state: DesktopState = {}, address = '') {
  await page.clock.setFixedTime(SAMPLE_NOW)
  await page.addInitScript((sample) => {
    const reply = (data: unknown) => Promise.resolve({ status: 200, data })
    const refused = () => Promise.resolve({ status: 503, data: null, error: 'Host not reachable' })
    const history = (id: string) => {
      const events = sample.conversations[id as keyof typeof sample.conversations] ?? []
      return reply({
        version: 1,
        logical_session_id: id,
        head: events.length,
        floor: 1,
        before: null,
        state: [],
        events,
      })
    }
    const known: Record<string, unknown> = {
      history,
      events: () => reply([]),
      boards: (id: string) => reply(sample.boards[id]?.list ?? []),
      readBoard: (id: string, _board: string, after: number) =>
        reply({ posts: (sample.boards[id]?.posts ?? []).filter(({ number }) => number > after) }),
      controls: (id: string) => reply(sample.controls[id] ?? null),
      searchModels: (id: string, query: string) => {
        const models = sample.controls[id]?.models ?? []
        const matches = models.filter(({ name }) => name.toLowerCase().includes(query))
        return reply({ matches, total_available: models.length })
      },
      decisions: (id: string) => reply(sample.decisions[id] ?? []),
      subscribeSession: (id: string, _after: number, onEvent: (event: unknown) => void) => {
        for (const event of sample.live) if (event.logical_session_id === id) onEvent(event)
        return () => {}
      },
      bridgeStatus: () => Promise.resolve(sample.remote),
      remoteAccount: () => Promise.resolve(sample.account),
      signInRemote: () =>
        Promise.resolve({ ok: false, error: 'The name or the password is wrong.' }),
      signOutRemote: () => Promise.resolve(true),
      bridgeConnect: () => Promise.resolve({ ok: true, error: null }),
      hasOwnMenu: () => false,
      watchCommands: () => () => {},
      watchBridge: () => () => {},
      notify: () => Promise.resolve(true),
      probeHarness: ({ command }: { command: string }) => reply(sample.probes[command]),
      saveHarness: () => reply(null),
      renameHarness: () => reply(null),
      saveSettings: () => reply(null),
      saveTierSetup: (setup: unknown) => reply({ setup, revision: 'next' }),
      startLogin: () =>
        reply({
          attempt_id: 'one',
          status: {
            state: 'awaiting_user',
            url: 'https://example.test/device',
            code: 'KFPX-72LD',
            message: 'Enter the code on the sign-in page.',
          },
        }),
      pollLogin: () => new Promise(() => {}),
      cancelLogin: () => reply(null),
      workspaceFolder: () => Promise.resolve('/home/reader/import'),
      openOtherFolder: () => Promise.resolve(),
    }
    Object.assign(window, {
      acpcLocal: new Proxy(known, {
        get: (target, name) =>
          sample.hostFails
            ? refused
            : (target[String(name)] ?? (() => reply(sample.lists[String(name)] ?? null))),
      }),
    })
  }, samples(state))
  await page.goto(`${DESKTOP_PAGE}${address}`)
  if (!STILL_RUNNING.includes(state.research)) return
  await page.getByRole('region', { name: /^Deep research:/ }).waitFor()
  await page.clock.setFixedTime(SAMPLE_NOW + RESEARCH_SECONDS * 1000)
  await page.getByText('3:12').waitFor()
}
