import { Skeleton } from '../../interface/feedback/Skeleton'
import { STRINGS } from '../../strings'

const LINES = ['w-2/5', 'w-11/12', 'w-full', 'w-4/5', 'w-5/6', 'w-3/5']

export function LoadingArtifact() {
  return (
    <div role="status" className="flex flex-col gap-3.5 p-4">
      <span className="sr-only">{STRINGS.frame.loading}</span>
      {LINES.map((width) => (
        <Skeleton key={width} className={`h-4 ${width}`} />
      ))}
    </div>
  )
}
