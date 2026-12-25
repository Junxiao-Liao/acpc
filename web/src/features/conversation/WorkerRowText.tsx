export function WorkerRowText({
  name,
  tier,
  status,
  tone,
  elapsed,
  details,
  usage = '',
}: {
  name: string
  tier?: string
  status: string
  tone: string
  elapsed: string
  details: string
  usage?: string
}) {
  return (
    <span className="worker-row-text">
      <span className="worker-row-heading">
        <span className="worker-row-name">{name}</span>
        {tier !== undefined && <span className="worker-tier-badge">{tier}</span>}
        <span className="activity-status" data-tone={tone}>
          {status}
        </span>
        <span className="worker-elapsed">{elapsed}</span>
      </span>
      <span className="worker-row-details">
        <span className="worker-row-activity">{details}</span>
        {usage !== '' && <span className="worker-row-usage">{usage}</span>}
      </span>
    </span>
  )
}
