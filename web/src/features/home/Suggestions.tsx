import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'

export type Suggestion = { label: string; text: string }

export function Suggestions({
  suggestions,
  onChoose,
}: {
  suggestions: readonly Suggestion[]
  onChoose: (text: string) => void
}) {
  return (
    <ul
      aria-label={STRINGS.home.suggestions}
      className="flex flex-wrap justify-center gap-2 pt-1 pb-6"
    >
      {suggestions.map(({ label, text }) => (
        <li key={label}>
          <Button size="small" className="rounded-full px-3.5" onClick={() => onChoose(text)}>
            {label}
          </Button>
        </li>
      ))}
    </ul>
  )
}
