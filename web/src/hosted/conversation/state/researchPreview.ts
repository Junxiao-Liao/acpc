import { createRowProjection } from '../../../features/conversation/timeline/rowProjection'
import type { Row } from '../../../features/conversation/timeline/rows'
import type { AttemptPreview, SessionEvent } from '../../types'

const NO_ROWS: readonly Row[] = []

export const showsResearch = (preview: AttemptPreview | null): boolean =>
  (preview?.events?.length ?? 0) > 0

export function researchPreviewRows(
  id: string,
  savedUntil: number,
  preview: AttemptPreview | null,
): readonly Row[] {
  if (preview === null || !showsResearch(preview)) return NO_ROWS
  const asked = {
    kind: 'prompt_submitted',
    turn_id: preview.turn_id,
    text: preview.prompt ?? '',
    research: preview.research,
    receivedAt: preview.since,
  }
  const projection = createRowProjection(id)
  for (const [index, event] of [asked, ...(preview.events ?? [])].entries()) {
    const seq = savedUntil + index + 1
    projection.apply({ ...event, logical_session_id: id, seq } as SessionEvent)
  }
  return projection.rows()
}
