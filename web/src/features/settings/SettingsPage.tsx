import { ChevronRight, type LucideIcon } from 'lucide-react'
import { type ReactNode, useState } from 'react'

import { classNames } from '../../interface/classNames'
import { Icon } from '../../interface/Icon'
import { STRINGS } from '../../strings'
import { Page } from '../frame/Page'
import { PHONE, useMediaQuery } from '../frame/useMediaQuery'
import { routeAddress, type SettingsSection } from '../navigation/routes'
import { SettingsActionsPlace } from './SettingsActions'

type SettingsEntry = {
  section: SettingsSection
  icon: LucideIcon
  content: () => ReactNode
}

const LINK =
  'flex items-center text-text-secondary transition-colors hover:bg-surface-hover hover:text-text aria-[current=page]:bg-surface-selected aria-[current=page]:font-medium aria-[current=page]:text-text'

function SectionLinks({
  entries,
  current,
  phone,
}: {
  entries: readonly SettingsEntry[]
  current: SettingsSection | null
  phone: boolean
}) {
  return (
    <nav
      aria-label={STRINGS.settings.title}
      className={
        phone
          ? 'divide-y divide-border overflow-hidden rounded-card border border-border bg-surface'
          : 'flex flex-col gap-0.5'
      }
    >
      {entries.map(({ section, icon }) => (
        <a
          key={section}
          href={routeAddress({ page: 'settings', section })}
          aria-current={section === current ? 'page' : undefined}
          className={classNames(
            LINK,
            phone ? 'h-13 gap-3 px-4 text-text' : 'h-9 gap-2.5 rounded-control px-2.5',
          )}
        >
          <Icon icon={icon} size={phone ? 'medium' : 'small'} />
          <span className="flex-1">{STRINGS.settings.sections[section]}</span>
          {phone && <Icon icon={ChevronRight} className="text-text-tertiary" />}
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
  const [place, setPlace] = useState<HTMLElement | null>(null)
  const chosen = entries.find((entry) => entry.section === section)

  if (phone && chosen === undefined)
    return (
      <Page title={STRINGS.settings.title}>
        <SectionLinks entries={entries} current={null} phone />
      </Page>
    )

  const shown = chosen ?? entries[0]
  const name = STRINGS.settings.sections[shown.section]
  const actions = <div ref={setPlace} className="flex items-center gap-2" />
  return (
    <SettingsActionsPlace value={place}>
      <Page
        title={phone ? name : STRINGS.settings.title}
        back={
          phone
            ? {
                label: STRINGS.settings.title,
                address: routeAddress({ page: 'settings', section: null }),
              }
            : undefined
        }
        actions={phone ? actions : undefined}
      >
        <div
          className={classNames(
            !phone &&
              'grid grid-cols-[11rem_minmax(0,1fr)] gap-x-8 lg:grid-cols-[12rem_minmax(0,1fr)] lg:gap-x-12',
          )}
        >
          {!phone && <SectionLinks entries={entries} current={shown.section} phone={false} />}
          <section aria-label={name} className="min-w-0">
            {!phone && (
              <header className="mb-4 flex min-h-9 items-center justify-between gap-3">
                <h2 className="text-heading font-semibold">{name}</h2>
                {actions}
              </header>
            )}
            {shown.content()}
          </section>
        </div>
      </Page>
    </SettingsActionsPlace>
  )
}
