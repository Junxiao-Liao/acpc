import { STRINGS } from '../../../strings'
import type { Research } from './researchTypes'
import { pageAddress, siteOf } from './sources'

const TEXT = STRINGS.research

export function happensNow({ step, activity, questions }: Research): string {
  if (step !== 'research') return TEXT.steps[step]
  const last = activity[activity.length - 1]
  if (last?.kind === 'page') return TEXT.reading(siteOf(last.text))
  if (last?.kind === 'search') return TEXT.searching(last.text)
  return questions.length === 0 ? TEXT.planning : TEXT.steps.research
}

export const stepNow = ({ step, questions }: Research): string =>
  step === 'research' && questions.length === 0 ? TEXT.planning : TEXT.steps[step]

export const lastingText = (seconds: number | undefined): string =>
  seconds === undefined ? '' : STRINGS.common.workers.elapsedLabel(seconds)

export function pageTitle(research: Research, url: string): string | undefined {
  const address = pageAddress(url)
  return research.passages.find((passage) => pageAddress(passage.url) === address)?.title
}

export const nothingFound = ({ questions, passages }: Research): boolean =>
  questions.length === 0 && passages.length === 0

export const canContinue = ({ end, report }: Research): boolean =>
  end !== undefined && (end.reason !== 'completed' || report === undefined)
