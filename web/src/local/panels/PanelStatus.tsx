import { ErrorNotice } from '../../interface/feedback/ErrorNotice'

export type PanelNotice = { text: string; failed: boolean }

export function PanelStatus({ notice }: { notice: PanelNotice | null }) {
  if (notice === null) return null
  if (notice.failed) return <ErrorNotice title={notice.text} />
  return (
    <p role="status" className="muted-block">
      {notice.text}
    </p>
  )
}
