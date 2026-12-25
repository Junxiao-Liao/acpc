import { STRINGS } from '../../strings'
import { LIMIT_CHOICES } from './tierSetup'

export function atOnceOptions(current: number) {
  const counts =
    LIMIT_CHOICES.includes(current) || current === 0
      ? LIMIT_CHOICES
      : [...LIMIT_CHOICES, current].sort((left, right) => left - right)
  return [
    { value: '0', label: STRINGS.tiers.noLimit },
    ...counts.map((count) => ({ value: String(count), label: String(count) })),
  ]
}
