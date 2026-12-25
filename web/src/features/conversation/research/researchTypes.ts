export type ResearchDepth = 'standard' | 'deep'

export type ResearchRequest = { depth: ResearchDepth; continues?: string }

export type QuestionState = 'open' | 'answered' | 'unanswered'

export type ResearchQuestion = { text: string; state: QuestionState }

export type Passage = {
  id: string
  url: string
  title: string
  excerpt: string
  opened: boolean
}

export type ResearchStep = 'research' | 'write' | 'check' | 'repair'

export type ResearchActivity = {
  id: string
  kind: 'search' | 'page' | Exclude<ResearchStep, 'research'>
  text: string
  worker?: string
}

export type CitationState = 'supported' | 'not_supported' | 'not_checked'

export type Citation = {
  source: number
  passage: string
  state: CitationState
  reason?: string
}

export type ResearchReport = {
  title: string
  citations: readonly Citation[]
  uncitedParagraphs: number
  checkedBy?: string
}

export type ResearchEndReason = 'completed' | 'time_limit' | 'no_web_access' | 'stopped' | 'failed'

export type ResearchEnd = { reason: ResearchEndReason; message?: string; seconds?: number }

export type Research = {
  turnId: string
  question: string
  depth: ResearchDepth
  startedAt?: number
  step: ResearchStep
  questions: readonly ResearchQuestion[]
  passages: readonly Passage[]
  activity: readonly ResearchActivity[]
  text?: string
  report?: ResearchReport
  end?: ResearchEnd
}
