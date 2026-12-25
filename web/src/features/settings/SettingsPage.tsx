import { ArrowLeft, type LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'

import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import { Page } from '../frame/Page'
import { PHONE, useMediaQuery } from '../frame/useMediaQuery'
import { routeAddress, type SettingsSection } from '../navigation/routes'

export type SettingsEntry = {
  section: SettingsSection
  icon: LucideIcon
  content: () => ReactNode
}

function SectionLinks({
  entries,
  current,
}: {
  entries: readonly SettingsEntry[]
  current: SettingsSection | null
}) {
  return (
    <nav aria-label={STRINGS.settings.title} className="flex flex-col gap-0.5">
      {entries.map(({ section, icon }) => (
        <a
          key={section}
          href={routeAddress({ page: 'settings', section })}
          aria-current={section === current ? 'page' : undefined}
          className="flex h-9 items-center gap-2.5 rounded-control px-2.5 text-text-secondary transition-colors hover:bg-surface-hover hover:text-text aria-[current=page]:bg-surface-selected aria-[current=page]:text-text touch:h-12"
        >
          <Icon icon={icon} />
          {STRINGS.settings.sections[section]}
        </a>
      ))}
    </nav>
  )
}

export function SettingsPage({
  section,
  entries,
}: {
  section: SettingsSection | null
  entries: readonly SettingsEntry[]
}) {
  const phone = useMediaQuery(PHONE)
  const chosen = entries.find((entry) => entry.section === section)
  const shown = chosen ?? (phone ? undefined : entries[0])
  return (
    <Page title={STRINGS.settings.title}>
      <div className="grid grid-cols-[minmax(0,1fr)] gap-x-12 md:grid-cols-[11rem_minmax(0,1fr)]">
        {(!phone || shown === undefined) && (
          <SectionLinks entries={entries} current={shown?.section ?? null} />
        )}
        {shown !== undefined && (
          <section
            aria-label={STRINGS.settings.sections[shown.section]}
            className="min-w-0 max-w-2xl"
          >
            <h2
              className={classNames(
                'mb-5 flex items-center gap-1 text-heading font-semibold',
                phone && '-ml-2',
              )}
            >
              {phone && (
                <a
                  href={routeAddress({ page: 'settings', section: null })}
                  aria-label={STRINGS.settings.title}
                  className="flex size-11 items-center justify-center rounded-control"
                >
                  <Icon icon={ArrowLeft} size="medium" />
                </a>
              )}
              {STRINGS.settings.sections[shown.section]}
            </h2>
            {shown.content()}
          </section>
        )}
      </div>
    </Page>
  )
}
