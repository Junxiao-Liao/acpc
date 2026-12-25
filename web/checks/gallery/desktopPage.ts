import type { Page } from '@playwright/test'

import { DECISION_ID, MODELS, QUESTION_ID, SAMPLE_NOW } from './samples/catalog'
import {
  approvalConversation,
  failedConversation,
  questionConversation,
  questionForm,
  repairConversation,
  runningConversation,
} from './samples/conversations'
import {
  HARNESSES,
  LOCAL_CONTROLS,
  PROFILES,
  REGISTRY,
  SESSION_IDS,
  SESSIONS,
  SETTINGS,
  TIER_SETUP,
} from './samples/desktop'
import { workerConversation } from './samples/workers'

export const DESKTOP_PAGE = 'http://localhost:4174/desktop-local.html'

export type DesktopState = { noHarness?: boolean; noSessions?: boolean; hostFails?: boolean }

const CONVERSATIONS = {
  [SESSION_IDS.repair]: repairConversation(SESSION_IDS.repair),
  [SESSION_IDS.running]: runningConversation(SESSION_IDS.running),
  [SESSION_IDS.approval]: approvalConversation(SESSION_IDS.approval, DECISION_ID),
  [SESSION_IDS.workers]: workerConversation(SESSION_IDS.workers),
  [SESSION_IDS.question]: questionConversation(SESSION_IDS.question, QUESTION_ID),
  [SESSION_IDS.failed]: failedConversation(SESSION_IDS.failed),
}

const ATTENTION = [
  { type: 'permission', kind: 'local', id: SESSION_IDS.approval, decision_id: DECISION_ID },
  { type: 'form', kind: 'local', id: SESSION_IDS.question, decision_id: QUESTION_ID },
]

function samples(state: DesktopState) {
  return {
    hostFails: state.hostFails === true,
    conversations: CONVERSATIONS,
    attention: ATTENTION,
    lists: {
      harnesses: state.noHarness === true ? [] : HARNESSES,
      registryCatalog: REGISTRY,
      settings: SETTINGS,
      tierSetup: { setup: TIER_SETUP, revision: 'first' },
      profiles: PROFILES,
      sessions: state.noSessions === true ? [] : SESSIONS,
      attention: state.noSessions === true ? [] : ATTENTION,
      controls: LOCAL_CONTROLS,
      searchModels: { matches: MODELS, total_available: MODELS.length },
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
      decisions: (id: string) =>
        reply(
          sample.attention
            .filter((item) => item.id === id)
            .map(({ type, decision_id }) => ({ type, card: { decision_id } })),
        ),
      subscribeSession: () => () => {},
      bridgeStatus: () => Promise.resolve(false),
      notify: () => Promise.resolve(true),
      workspaceFolder: () => Promise.resolve('/home/reader/import'),
      openOtherFolder: () => Promise.resolve(true),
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
}
