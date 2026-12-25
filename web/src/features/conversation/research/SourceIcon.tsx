import { classNames } from '../../../interface/classNames'
import type { Source } from './sources'

const TONES = [
  'bg-info-soft text-info',
  'bg-accent-soft text-accent',
  'bg-warning-soft text-warning',
  'bg-surface-selected text-text-secondary',
]

const SHORT_PART = 3
const SHOWN_IN_STACK = 4

function nameOf(site: string): string {
  const parts = site.split('.')
  const last = parts.length - 2
  const ownsShortPart = last > 0 && (parts[last]?.length ?? 0) <= SHORT_PART
  return (ownsShortPart ? parts[last - 1] : parts[Math.max(0, last)]) ?? site
}

const toneOf = (name: string): string => {
  const sum = [...name].reduce((total, letter) => total + (letter.codePointAt(0) ?? 0), 0)
  return TONES[sum % TONES.length] ?? ''
}

export function SourceIcon({ site, className }: { site: string; className?: string }) {
  const name = nameOf(site)
  return (
    <span
      aria-hidden="true"
      className={classNames(
        'grid size-5 shrink-0 place-items-center rounded-small text-note font-semibold uppercase select-none',
        toneOf(name),
        className,
      )}
    >
      {name.charAt(0)}
    </span>
  )
}

export function SourceStack({ sources }: { sources: readonly Source[] }) {
  const sites = [...new Set(sources.map(({ site }) => site))].slice(-SHOWN_IN_STACK)
  if (sites.length === 0) return null
  return (
    <span className="flex shrink-0">
      {sites.map((site) => (
        <SourceIcon
          key={site}
          site={site}
          className="rounded-full ring-2 ring-surface not-first:-ml-1"
        />
      ))}
    </span>
  )
}
