import { Ellipsis, UserMinus, UserPlus } from 'lucide-react'
import { Fragment, useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { SettingsActions } from '../../features/settings/SettingsActions'
import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { Badge } from '../../interface/feedback/Badge'
import { LoadProblem } from '../../interface/feedback/LoadProblem'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { Menu, MenuItem } from '../../interface/overlays/Menu'
import { RoundMark } from '../../interface/RoundMark'
import { STRINGS } from '../../strings'
import { AddPersonDialog } from './AddPersonDialog'
import { addPerson, listPeople, type Person, removePerson } from './api'
import { useServerValue } from './useServerValue'

const TEXT = STRINGS.administration.people

const dayOf = (seconds: number): string =>
  new Date(seconds * 1000).toLocaleDateString(STRINGS.common.locale, { dateStyle: 'medium' })

function detailOf(person: Person, you: string): string | undefined {
  if (person.email === you) return TEXT.you
  return person.added_at === undefined ? undefined : TEXT.added(dayOf(person.added_at))
}

const Address = ({ email }: { email: string }) =>
  email.split(/(?=[.@])/).map((part, place, parts) => (
    <Fragment key={parts.slice(0, place + 1).join('')}>
      <wbr />
      {part}
    </Fragment>
  ))

export function PeopleSettings({ you }: { you: string }) {
  const people = useServerValue(listPeople)
  const [adding, setAdding] = useState(false)
  const [removing, setRemoving] = useState<string | null>(null)
  if (people.value === null)
    return people.failed ? <LoadProblem text={TEXT.notLoaded} retry={people.load} /> : null

  return (
    <>
      <SettingsActions>
        <Button variant="primary" icon={UserPlus} onClick={() => setAdding(true)}>
          {TEXT.add}
        </Button>
      </SettingsActions>
      <SettingGroup>
        {people.value.map((person) => (
          <SettingRow
            key={person.email}
            title={<Address email={person.email} />}
            detail={detailOf(person, you)}
            leading={<RoundMark size="large" mark={person.email.charAt(0).toUpperCase()} />}
          >
            {person.admin ? (
              <Badge>{TEXT.admin}</Badge>
            ) : (
              <Menu
                align="end"
                trigger={
                  <IconButton
                    icon={Ellipsis}
                    label={TEXT.options(person.email)}
                    className="-my-1 -mr-2"
                  />
                }
              >
                <MenuItem danger icon={UserMinus} onSelect={() => setRemoving(person.email)}>
                  {TEXT.removeButton}
                </MenuItem>
              </Menu>
            )}
          </SettingRow>
        ))}
      </SettingGroup>
      {adding && (
        <AddPersonDialog
          working={people.working}
          onClose={() => setAdding(false)}
          onAdd={(email) => people.change(() => addPerson(email), TEXT.notAdded)}
        />
      )}
      {removing !== null && (
        <ConfirmDialog
          open
          danger
          title={TEXT.removeTitle(removing)}
          text={TEXT.removeText}
          confirm={TEXT.removeButton}
          onClose={() => setRemoving(null)}
          onConfirm={() => {
            setRemoving(null)
            void people.change(() => removePerson(removing), TEXT.notRemoved)
          }}
        />
      )}
    </>
  )
}
