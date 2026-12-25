import { joinParts, STRINGS } from '../../../strings'
import { type Fields, firstNumber, firstText, identifier, record } from '../timeline/values'
import type { SessionEvent } from '../types'
import type {
  Citation,
  CitationState,
  Passage,
  QuestionState,
  Research,
  ResearchActivity,
  ResearchDepth,
  ResearchEnd,
  ResearchEndReason,
  ResearchQuestion,
  ResearchRequest,
  ResearchStep,
} from './researchTypes'

const oneOf =
  <Value extends string>(...values: readonly Value[]) =>
  (value: unknown): Value | undefined =>
    values.find((candidate) => candidate === value)

const depthIn = oneOf<ResearchDepth>('standard', 'deep')
const questionStateIn = oneOf<QuestionState>('open', 'answered', 'unanswered')
const stepIn = oneOf<ResearchStep>('research', 'write', 'check', 'repair')
const activityKindIn = oneOf<'search' | 'page'>('search', 'page')
const citationStateIn = oneOf<CitationState>('supported', 'not_supported', 'not_checked')
const endReasonIn = oneOf<ResearchEndReason>(
  'completed',
  'time_limit',
  'no_web_access',
  'stopped',
  'failed',
)

const items = (value: unknown): Fields[] =>
  (Array.isArray(value) ? value : []).map(record).filter((item): item is Fields => item !== null)

const withChanged = <Item extends { id: string }>(list: readonly Item[], item: Item): Item[] =>
  list.some(({ id }) => id === item.id)
    ? list.map((known) => (known.id === item.id ? item : known))
    : [...list, item]

export const researchKey = (turnId: string): string => `research:${turnId}`

const REPORT_MESSAGE = /^research-(.+)$/

export const reportTurn = (messageId: string | null): string | undefined =>
  REPORT_MESSAGE.exec(messageId ?? '')?.[1]

export const newResearch = (turnId: string): Research => ({
  turnId,
  question: '',
  depth: 'standard',
  step: 'research',
  questions: [],
  passages: [],
  activity: [],
})

export function requestedResearch(event: SessionEvent): ResearchRequest | undefined {
  const request = record(event.research)
  if (request === null) return undefined
  const continues = identifier(request.continues)
  const depth = depthIn(request.depth) ?? 'standard'
  return continues === null ? { depth } : { depth, continues }
}

export function startedResearch(event: SessionEvent): Research | null {
  const turnId = identifier(event.turn_id)
  const request = requestedResearch(event)
  if (turnId === null || request === undefined) return null
  return {
    ...newResearch(turnId),
    question: firstText(event.text) ?? '',
    depth: request.depth,
    startedAt: event.receivedAt,
  }
}

const questionsIn = (update: Fields): ResearchQuestion[] =>
  items(update.questions).map((question) => ({
    text: firstText(question.text) ?? '',
    state: questionStateIn(question.state) ?? 'open',
  }))

function passageIn(update: Fields): Passage | null {
  const id = identifier(update.id)
  const url = firstText(update.url)
  if (id === null || url === undefined) return null
  return {
    id,
    url,
    title: firstText(update.title) ?? url,
    excerpt: firstText(update.excerpt) ?? '',
    opened: update.origin !== 'unseen',
  }
}

function activityIn(update: Fields): ResearchActivity | null {
  const id = identifier(update.id)
  const kind = activityKindIn(update.kind)
  const text = firstText(update.text)
  if (id === null || kind === undefined || text === undefined) return null
  return { id, kind, text, worker: firstText(update.worker) }
}

const citationsIn = (update: Fields): Citation[] =>
  items(update.citations).map((citation) => ({
    source: firstNumber(citation.source) ?? 0,
    passage: firstText(citation.passage) ?? '',
    state: citationStateIn(citation.state) ?? 'not_checked',
    reason: firstText(citation.reason),
  }))

function checkedBy(update: Fields): string | undefined {
  const agent = record(update.checked_by)
  const name = joinParts(
    [firstText(agent?.harness), firstText(agent?.model)],
    STRINGS.common.separators.slash,
  )
  return name === '' ? undefined : name
}

function endIn(update: Fields): ResearchEnd {
  const elapsed = firstNumber(update.elapsed_ms)
  return {
    reason: endReasonIn(update.reason) ?? 'completed',
    message: firstText(update.message),
    seconds: elapsed === undefined ? undefined : Math.round(elapsed / 1000),
  }
}

const PARTS: Record<string, (research: Research, update: Fields) => Partial<Research>> = {
  plan: (_, update) => ({ questions: questionsIn(update) }),
  passage: ({ passages }, update) => {
    const passage = passageIn(update)
    return passage === null ? {} : { passages: withChanged(passages, passage) }
  },
  activity: ({ activity }, update) => {
    const done = activityIn(update)
    return done === null ? {} : { activity: withChanged(activity, done) }
  },
  step: ({ activity }, update) => {
    const step = stepIn(update.step)
    if (step === undefined) return {}
    if (step === 'research') return { step }
    const id = `step-${String(activity.length)}`
    return { step, activity: [...activity, { id, kind: step, text: '' }] }
  },
  report: (_, update) => ({
    report: {
      title: firstText(update.title) ?? '',
      citations: citationsIn(update),
      uncitedParagraphs: firstNumber(update.uncited_paragraphs) ?? 0,
      checkedBy: checkedBy(update),
    },
  }),
  end: (_, update) => ({ end: endIn(update) }),
}

export function researchAfter(research: Research, update: Fields): Research {
  const part = PARTS[String(update.part)]
  return part === undefined ? research : { ...research, ...part(research, update) }
}

const CRASHED = 'interrupted_by_crash'

export function endedResearch(
  research: Research,
  event: Pick<SessionEvent, 'kind' | 'reason'>,
): Research {
  if (research.end !== undefined) return research
  const reason = firstText(event.reason)
  const failed = event.kind === 'prompt_failed' && reason !== CRASHED
  return {
    ...research,
    end: failed ? { reason: 'failed', message: reason } : { reason: 'stopped' },
  }
}

const SCOPE = 'research:'

export const inResearch = (parentId: string | null): boolean => parentId?.startsWith(SCOPE) === true
