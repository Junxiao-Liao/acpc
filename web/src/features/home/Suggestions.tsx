import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'

export type Suggestion = { label: string; text: string; research?: boolean }

export function Suggestions({
  suggestions,
  onChoose,
}: {
  suggestions: readonly Suggestion[]
  onChoose: (suggestion: Suggestion) => void
}) {
  return (
    <ul
      aria-label={STRINGS.home.suggestions}
      className="flex flex-wrap justify-center gap-2 pt-1 pb-6"
    >
      {suggestions.map((suggestion) => (
        <li key={suggestion.label}>
          <Button size="small" className="rounded-full px-3.5" onClick={() => onChoose(suggestion)}>
            {suggestion.label}
          </Button>
        </li>
      ))}
    </ul>
  )
}
