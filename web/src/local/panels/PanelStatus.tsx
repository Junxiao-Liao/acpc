export type PanelNotice = { text: string; failed: boolean }

export function PanelStatus({ notice }: { notice: PanelNotice | null }) {
  return (
    notice !== null && (
      <p role={notice.failed ? 'alert' : 'status'} className="muted-block">
        {notice.text}
      </p>
    )
  )
}
