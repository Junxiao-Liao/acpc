import { type LucideIcon, X } from 'lucide-react'

import { Icon } from '../../../../interface/Icon'
import { STRINGS } from '../../../../strings'

export type ChosenThing = { id: string; label: string; icon: LucideIcon; remove: () => void }

export function ChosenPill({ label, icon, remove }: ChosenThing) {
  return (
    <button
      type="button"
      aria-label={STRINGS.chat.composer.removeChoice(label)}
      onClick={remove}
      className="group/pill inline-flex h-8 min-w-0 select-none items-center gap-1.5 rounded-full bg-accent-soft px-2.5 text-meta font-medium text-accent touch:h-11"
    >
      <Icon icon={icon} className="group-hover/pill:hidden touch:hidden" />
      <Icon icon={X} className="hidden group-hover/pill:block touch:block" />
      <span className="truncate">{label}</span>
    </button>
  )
}
