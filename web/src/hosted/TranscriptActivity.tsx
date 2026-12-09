import type { Activity } from './activityProjection'

export function TranscriptActivity({ activity }: { activity: Activity }) {
  const category = activity.kind === 'tool' ? 'Tool' : 'Worker'
  return (
    <li className="transcript-activity">
      <span className="activity-category">{category}</span>
      <span className="activity-title">{activity.title ?? activity.name ?? category}</span>
      <span className="activity-status" data-tone={activity.tone}>
        {activity.status}
      </span>
    </li>
  )
}
