import type { Page, Route } from '@playwright/test'

import {
  ATTENTION,
  CHAT_IDS,
  CHATS,
  controlsOf,
  DECISION_ID,
  PROJECT_FILES,
  PROJECTS,
  QUESTION_ID,
  SAMPLE_NAME,
  SAMPLE_NOW,
  SECRET_ID,
  TARGETS,
  WORK_IDS,
  WORKS,
} from './samples/catalog'
import {
  artifactConversation,
  failedConversation,
  repairConversation,
  runningConversation,
} from './samples/conversations'
import { approvalConversation, questionConversation, questionForm } from './samples/decisions'
import type { SampleEvent } from './samples/eventLog'
import { DEVICE_SIGN_IN, MY_MODELS, SHARED_MODELS, WAITING_SIGN_IN } from './samples/serverModels'
import { SWARM_POSTS, swarmBoard, swarmConversation } from './samples/swarm'
import { workerConversation } from './samples/workers'

export type HostedState = {
  signedIn?: boolean
  admin?: boolean
  empty?: boolean
  catalogFails?: boolean
  secret?: SampleEvent[]
  attempt?: Record<string, unknown>
}

const CONVERSATIONS: Record<string, SampleEvent[]> = {
  [CHAT_IDS.repair]: repairConversation(CHAT_IDS.repair),
  [CHAT_IDS.failed]: failedConversation(CHAT_IDS.failed),
  [CHAT_IDS.artifact]: artifactConversation(CHAT_IDS.artifact),
  [WORK_IDS.running]: runningConversation(WORK_IDS.running),
  [WORK_IDS.approval]: approvalConversation(WORK_IDS.approval, DECISION_ID),
  [WORK_IDS.workers]: workerConversation(WORK_IDS.workers),
  [WORK_IDS.offline]: repairConversation(WORK_IDS.offline),
  [WORK_IDS.question]: questionConversation(WORK_IDS.question, QUESTION_ID),
  [WORK_IDS.swarm]: swarmConversation(WORK_IDS.swarm),
  [WORK_IDS.changed]: repairConversation(WORK_IDS.changed),
}

const PEOPLE = [
  { name: SAMPLE_NAME, admin: true, added_at: 1_760_000_000 },
  { name: 'ada', admin: false, added_at: 1_765_500_000 },
  {
    name: 'grace.with.a.rather.long.name@mail.example.test',
    admin: false,
    added_at: 1_760_100_000,
  },
]

const LOG = [
  ['info', 'reader signed in from 203.0.113.24', ''],
  ['warning', 'Wrong password for ada from 198.51.100.7', ''],
  ['error', 'OpenCode not ready', 'error sending request for url: connection timed out'],
  ['error', 'The agent stopped', 'openrouter: 429 too many requests\nretry after 60 seconds'],
  ['info', 'lh 0.9.4 installed', ''],
  ['info', 'Backup made', ''],
  ['info', 'Account grace.with.a.rather.long.name@mail.example.test added', ''],
  ['info', 'Server 0.5.1 started', ''],
].map(([level, text, details], place) => ({
  id: 8 - place,
  at_ms: SAMPLE_NOW - place * 2_700_000,
  level,
  text,
  details,
}))

const QUIET_STREAM = {
  contentType: 'text/event-stream',
  body: 'retry: 3600000\n: open\n\n',
}

const MEGABYTE = 1024 * 1024
const SERVER = {
  version: '0.5.0',
  last_backup_at: Math.floor(SAMPLE_NOW / 1000) - 5 * 3600,
  memory: { used: 1240 * MEGABYTE, total: 1960 * MEGABYTE },
  disk: { used: 17_300 * MEGABYTE, total: 39_000 * MEGABYTE },
  parts: [
    { name: 'texts', bytes: 84 * MEGABYTE },
    { name: 'chat_files', bytes: 3_420 * MEGABYTE },
    { name: 'harnesses', bytes: 830 * MEGABYTE },
    { name: 'temporary', bytes: 1.5 * MEGABYTE },
    { name: 'backups', bytes: 260 * MEGABYTE },
  ],
  limits: { chat_mb: 500, person_mb: 2000, everybody_mb: 19_500 },
  people: [
    { name: 'grace.with.a.rather.long.name@mail.example.test', bytes: 1_910 * MEGABYTE },
    { name: SAMPLE_NAME, bytes: 1_480 * MEGABYTE },
    { name: 'ada', bytes: 114 * MEGABYTE },
  ],
}

type Answer = Parameters<Route['fulfill']>[0]
type Handler = (url: URL, state: HostedState, method: string) => Answer

const json = (value: unknown): Answer => ({ json: value })
const MISSING: Answer = { status: 404, body: 'not found' }

function conversationAnswer(url: URL, state: HostedState): Answer {
  const [, group, id, part] =
    /^\/api\/(cloud\/chats|works|secret-chats)\/([^/]+)\/([a-z]+)/.exec(url.pathname) ?? []
  const events = id === SECRET_ID ? (state.secret ?? []) : (CONVERSATIONS[id] ?? [])
  if (group === 'cloud/chats' && !CHATS.some((chat) => chat.id === id)) return MISSING
  const controls = controlsOf(WORKS.find((work) => work.id === id)?.harness)
  const after = Number(url.searchParams.get('after_seq') ?? 0)
  const answers: Record<string, Answer> = {
    events: json(events.filter((event) => event.seq > after)),
    history: json({
      version: 1,
      logical_session_id: id,
      head: events.length,
      floor: 1,
      before: null,
      state: [],
      events,
    }),
    boards: json(url.pathname.endsWith('/posts') ? { posts: SWARM_POSTS } : [swarmBoard]),
    stream: QUIET_STREAM,
    preview: QUIET_STREAM,
    attempt: json(state.attempt),
    targets: json(TARGETS),
    controls: json(controls),
    models: json({ matches: controls.models, total_available: controls.models.length }),
    forms: json(questionForm(QUESTION_ID)),
    files: json({
      files: [{ path: 'import/stations.rs' }, { path: 'import/compare.rs' }],
      truncated: false,
    }),
  }
  return answers[part] ?? MISSING
}

const list =
  (values: unknown[]): Handler =>
  (url, state) => {
    if (state.catalogFails === true) return { status: 503, body: 'unavailable' }
    if (state.empty === true || url.searchParams.has('before')) return json([])
    const project = url.searchParams.get('project_id')
    return json(
      project === null
        ? values
        : values.filter((value) => (value as { project_id?: string }).project_id === project),
    )
  }

const ROUTES: Record<string, Handler> = {
  '/api/cloud/projects': list(PROJECTS),
  '/api/cloud/chats': list(CHATS),
  '/api/works': list(WORKS),
  '/api/attention': list(ATTENTION),
  '/api/cloud/targets': () => json(TARGETS),
  '/api/cloud/catalog/changes': () => QUIET_STREAM,
  '/api/live/changes': () => QUIET_STREAM,
  '/api/secret-chats': list([{ id: SECRET_ID, title: null }]),
  '/api/admin/people': () => json(PEOPLE),
  '/api/admin/server': () => json(SERVER),
  '/api/admin/server/limits': () => json(SERVER),
  '/api/admin/harnesses': () => json(SHARED_MODELS),
  '/api/my-harnesses': () => json(MY_MODELS),
  '/api/my-harnesses/agy/sign-ins/google/attempt': () => json(WAITING_SIGN_IN),
  '/api/my-harnesses/opencode/sign-ins/chatgpt/attempt': () => json(DEVICE_SIGN_IN),
  '/api/auth/sign-in': () => ({ status: 401, body: 'wrong name or password' }),
  '/api/admin/log': (url) =>
    json(
      LOG.filter(({ level }) => url.searchParams.get('problems') !== 'true' || level !== 'info'),
    ),
  '/api/auth/logout': () => ({ status: 204 }),
}

export async function openHostedPage(page: Page, state: HostedState = {}, address = '/') {
  await page.clock.setFixedTime(SAMPLE_NOW)
  await page.addInitScript((attempt) => {
    window.EventSource = class extends EventTarget {
      onopen: (() => void) | null = null
      constructor(source: string) {
        super()
        setTimeout(() => {
          this.dispatchEvent(new Event('open'))
          this.onopen?.()
          if (attempt === undefined || !source.endsWith('/preview')) return
          this.dispatchEvent(new MessageEvent('preview', { data: JSON.stringify(attempt) }))
        })
      }
      close() {}
    } as unknown as typeof EventSource
  }, state.attempt)
  await page.route('**/api/**', (route) => {
    const url = new URL(route.request().url())
    const method = route.request().method()
    if (url.pathname === '/api/auth/session')
      return route.fulfill(
        state.signedIn === false
          ? { status: 401 }
          : { json: { name: SAMPLE_NAME, admin: state.admin } },
      )
    const projectFile = /^\/api\/cloud\/projects\/[^/]+\/files\/?(.*)$/.exec(url.pathname)
    if (projectFile !== null)
      return route.fulfill(
        json(
          projectFile[1] === ''
            ? PROJECT_FILES
            : PROJECT_FILES.find((file) => file.id === projectFile[1]),
        ),
      )
    const handler = ROUTES[url.pathname]
    return route.fulfill(
      handler === undefined ? conversationAnswer(url, state) : handler(url, state, method),
    )
  })
  await page.goto(address)
}
