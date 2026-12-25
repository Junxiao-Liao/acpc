import { classNames } from '../../../../interface/classNames'
import type { ReportHeading } from './reportText'

export function ReportContents({
  headings,
  current,
  onChoose,
}: {
  headings: readonly ReportHeading[]
  current: string | undefined
  onChoose: (id: string) => void
}) {
  const top = Math.min(...headings.map(({ level }) => level))
  return (
    <ol className="flex flex-col gap-px">
      {headings.map(({ id, text, level }) => (
        <li key={id}>
          <button
            type="button"
            aria-current={id === current ? 'true' : undefined}
            onClick={() => onChoose(id)}
            className={classNames(
              'w-full rounded-control px-3 py-1.5 text-left wrap-anywhere transition-colors hover:bg-surface-hover touch:min-h-11',
              level > top && 'pl-6',
              id === current ? 'bg-surface-hover font-medium' : 'text-text-secondary',
            )}
          >
            {text}
          </button>
        </li>
      ))}
    </ol>
  )
}
