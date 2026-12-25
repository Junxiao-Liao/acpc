import { memo } from 'react'

import { FinishedResearch } from './FinishedResearch'
import { RunningResearch } from './RunningResearch'
import type { Research } from './researchTypes'
import { UnfinishedResearch } from './UnfinishedResearch'

export const ResearchView = memo(function ResearchView({
  research,
  latest,
}: {
  research: Research
  latest: boolean
}) {
  const { end, report, text } = research
  if (end === undefined) return <RunningResearch research={research} />
  if (report === undefined || text === undefined)
    return <UnfinishedResearch research={research} end={end} latest={latest} />
  return <FinishedResearch research={research} report={report} text={text} latest={latest} />
})
