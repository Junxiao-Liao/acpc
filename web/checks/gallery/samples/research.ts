import { CHAT_IDS } from './catalog'
import {
  agentUpdate,
  answered,
  asked,
  askedArguments,
  eventLog,
  finished,
  harnessBound,
  permissionRequested,
  type SampleEvent,
  type SampleStep,
} from './eventLog'
import {
  CITATIONS,
  PASSAGES,
  QUESTIONS,
  REPORT,
  REPORT_TITLE,
  UNCHECKED_CITATIONS,
  UNCHECKED_REPORT,
  UNCITED_REPORT,
  VISITED,
} from './report'

const TURN = 'turn-research'
const ASKED_PAGE = VISITED[1].text
export const WEB_DECISION = 'web-reading'
export const RESEARCH_QUESTION =
  'Which effects did cities measure after they closed streets in front of schools?'

type QuestionState = 'open' | 'answered' | 'unanswered'

const beginning = [
  harnessBound('claude', 'claude-opus-5'),
  asked('turn-1', 'I prepare a talk for the parents of our school. Can you help me with it?'),
  answered('message-1', 'Gladly. Tell me what the talk is about and how long it may take.'),
  finished('turn-1'),
]

const question: SampleStep = {
  ...asked(TURN, RESEARCH_QUESTION),
  research: { depth: 'standard' },
}

export const ADDED_TEXT = 'Please look at villages too, not only at cities.'

const added: SampleStep = {
  ...asked(TURN, ADDED_TEXT),
  source_turn_id: 'turn-added',
  steered: true,
}

const researchUpdate =
  (session: string) =>
  (part: string, fields: Record<string, unknown>): SampleStep => ({
    kind: 'orchestration_update',
    session_id: session,
    update: { sessionUpdate: 'research_update', turn_id: TURN, part, ...fields },
  })

type Update = ReturnType<typeof researchUpdate>

const plan = (update: Update, states: readonly QuestionState[]) =>
  update('plan', { questions: QUESTIONS.map((text, index) => ({ text, state: states[index] })) })

const passages = (update: Update, from: number, to: number) =>
  PASSAGES.slice(from, to).map(({ unseen, ...passage }, index) =>
    update('passage', {
      id: `p${String(from + index + 1)}`,
      ...passage,
      origin: unseen === true ? 'unseen' : 'tool_output',
    }),
  )

const visits = (update: Update, from: number, to: number) =>
  VISITED.slice(from, to).map((visit, index) =>
    update('activity', { id: `activity-${String(from + index)}`, ...visit }),
  )

const worker = (session: string, name: string, tier: string, seq: number, state: string) => ({
  kind: 'orchestration_update',
  session_id: session,
  update: {
    sessionUpdate: 'subagent_update',
    sessionId: `native-${name}`,
    title: name,
    state: { state },
    parent_session_id: name === 'research' ? `research:${TURN}` : 'native-research',
    tier,
    worker_name: name,
    spawn_seq: seq,
    harness_id: tier === 'middle' ? 'claude' : 'codex',
    model_id: tier === 'middle' ? 'claude-opus-5' : 'gpt-5.5-mini',
    effort: 'medium',
  },
})

const reading = (session: string, update: Update) => [
  update('step', { step: 'research' }),
  worker(session, 'research', 'middle', 1, 'running'),
  plan(update, ['open', 'open', 'open', 'open', 'open']),
  ...visits(update, 0, 3),
  ...passages(update, 0, 2),
  worker(session, 'worker-1', 'worker', 2, 'running'),
  ...visits(update, 3, 4),
  ...passages(update, 2, 3),
  plan(update, ['answered', 'answered', 'open', 'open', 'open']),
  ...visits(update, 4, 5),
]

const everythingRead = (session: string, update: Update) => [
  ...reading(session, update),
  ...passages(update, 3, 4),
  ...visits(update, 5, 9),
  ...passages(update, 4, 8),
  worker(session, 'worker-1', 'worker', 2, 'idle'),
  plan(update, ['answered', 'answered', 'answered', 'answered', 'answered']),
  update('step', { step: 'write' }),
  update('step', { step: 'check' }),
]

const FOUND = { searches: 3, pages: 6, passages: 8 }

type Written = { text: string; citations: readonly object[]; checked: boolean }

const CHECKED: Written = { text: REPORT, citations: CITATIONS, checked: true }
const UNCHECKED: Written = {
  text: UNCHECKED_REPORT,
  citations: UNCHECKED_CITATIONS,
  checked: false,
}
const UNCITED: Written = { text: UNCITED_REPORT, citations: [], checked: false }

const report = (update: Update, { text, citations, checked }: Written) => [
  agentUpdate({
    sessionUpdate: 'agent_message',
    messageId: `research-${TURN}`,
    content: { type: 'text', text },
  }),
  update('report', {
    title: REPORT_TITLE,
    message_id: `research-${TURN}`,
    citations,
    uncited_paragraphs: citations.length === 0 ? 9 : 1,
    ...(checked ? { checked_by: { harness: 'codex', model: 'gpt-5.5' } } : {}),
  }),
]

const ended = (
  session: string,
  update: Update,
  reason: string,
  seconds: number,
  more: Record<string, unknown> = {},
) => [
  worker(session, 'research', 'middle', 1, 'idle'),
  update('end', { reason, ...FOUND, elapsed_ms: seconds * 1000, ...more }),
]

type Ending = (session: string, update: Update) => SampleStep[]

const finishedWith =
  (written: Written): Ending =>
  (session, update) => [
    ...everythingRead(session, update),
    ...report(update, written),
    ...ended(session, update, 'completed', 372),
    finished(TURN),
  ]

export const RESEARCH_ENDINGS = {
  planning: (_, update) => [update('step', { step: 'research' })],
  running: reading,
  added: (session, update) => [...reading(session, update), added, ...visits(update, 5, 6)],
  stoppedAfterText: (session, update) => [
    ...reading(session, update),
    added,
    worker(session, 'worker-1', 'worker', 2, 'idle'),
    ...ended(session, update, 'stopped', 141),
    { kind: 'prompt_cancelled', turn_id: TURN },
  ],
  asking: (session, update) => [
    update('step', { step: 'research' }),
    worker(session, 'research', 'middle', 1, 'running'),
    plan(update, ['open', 'open', 'open', 'open', 'open']),
    {
      kind: 'orchestration_update',
      session_id: 'native-research',
      update: {
        sessionUpdate: 'tool_call',
        toolCallId: 'fetch-1',
        title: `Fetch ${ASKED_PAGE}`,
        kind: 'fetch',
        status: 'pending',
        rawInput: { url: ASKED_PAGE },
      },
    },
    permissionRequested(WEB_DECISION, `Fetch ${ASKED_PAGE}`, {
      content: [askedArguments(`url: ${ASKED_PAGE}`)],
      origin: 'research',
      web_for_research: true,
    }),
  ],
  checking: everythingRead,
  finished: finishedWith(CHECKED),
  unchecked: finishedWith(UNCHECKED),
  uncited: finishedWith(UNCITED),
  timeLimit: (session, update) => [
    ...reading(session, update),
    ...passages(update, 3, 7),
    plan(update, ['answered', 'answered', 'answered', 'answered', 'unanswered']),
    ...report(update, CHECKED),
    worker(session, 'worker-1', 'worker', 2, 'idle'),
    ...ended(session, update, 'time_limit', 1200),
    finished(TURN),
  ],
  stoppedWithReport: (session, update) => [
    ...reading(session, update),
    ...passages(update, 3, 7),
    ...report(update, CHECKED),
    worker(session, 'worker-1', 'worker', 2, 'idle'),
    ...ended(session, update, 'stopped', 600),
    { kind: 'prompt_cancelled', turn_id: TURN },
  ],
  stopped: (session, update) => [
    ...reading(session, update),
    worker(session, 'worker-1', 'worker', 2, 'idle'),
    ...ended(session, update, 'stopped', 141),
    { kind: 'prompt_cancelled', turn_id: TURN },
  ],
  noWebAccess: (_, update) => [
    update('step', { step: 'research' }),
    update('end', {
      reason: 'no_web_access',
      message: 'The web search tool of this harness answered “permission denied”.',
      searches: 1,
      pages: 0,
      passages: 0,
      elapsed_ms: 9_000,
    }),
    finished(TURN),
  ],
  failed: (session, update) => [
    ...reading(session, update),
    worker(session, 'worker-1', 'worker', 2, 'idle'),
    ...ended(session, update, 'failed', 95, { message: 'The harness closed its connection.' }),
    { kind: 'prompt_failed', turn_id: TURN, reason: 'The harness closed its connection.' },
  ],
} satisfies Record<string, Ending>

export const RESEARCH_ATTEMPT = {
  status: 'generating',
  request_id: 'research-request',
  turn_id: TURN,
  prompt: RESEARCH_QUESTION,
  research: { depth: 'standard' },
  events_start: 0,
  events: reading(CHAT_IDS.repair, researchUpdate(CHAT_IDS.repair)).filter(
    ({ update }) => (update as { sessionUpdate: string }).sessionUpdate === 'research_update',
  ),
}

export type ResearchEnding = keyof typeof RESEARCH_ENDINGS

export const researchConversation = (sessionId: string, ending: ResearchEnding): SampleEvent[] =>
  eventLog(sessionId, [
    ...beginning,
    question,
    ...RESEARCH_ENDINGS[ending](sessionId, researchUpdate(sessionId)),
  ])

export const reportAddress = (sessionId: string): string => `#/session/${sessionId}/report/${TURN}`
