import { Ellipsis, KeyRound, UserMinus, UserPlus } from 'lucide-react'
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
import { addPerson, listPeople, type Person, removePerson, setPassword } from './api'
import { PersonDialog } from './PersonDialog'
import { useServerValue } from './useServerValue'

const TEXT = STRINGS.administration.people

const dayOf = (seconds: number): string =>
  new Date(seconds * 1000).toLocaleDateString(STRINGS.common.locale, { dateStyle: 'medium' })

function detailOf(person: Person, you: string): string {
  if (person.name === you) return TEXT.you
  return TEXT.added(dayOf(person.added_at))
}

const BreakableName = ({ name }: { name: string }) =>
  name.split(/(?=[.@])/).map((part, place, parts) => (
    <Fragment key={parts.slice(0, place + 1).join('')}>
      <wbr />
      {part}
    </Fragment>
  ))

export function PeopleSettings({ you }: { you: string }) {
  const people = useServerValue(listPeople)
  const [adding, setAdding] = useState(false)
  const [renewing, setRenewing] = useState<string | null>(null)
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
            key={person.name}
            title={<BreakableName name={person.name} />}
            detail={detailOf(person, you)}
            leading={<RoundMark size="large" mark={person.name.charAt(0).toUpperCase()} />}
          >
            {person.admin ? (
              <Badge>{TEXT.admin}</Badge>
            ) : (
              <Menu
                align="end"
                trigger={
                  <IconButton
                    icon={Ellipsis}
                    label={TEXT.options(person.name)}
                    className="-my-1 -mr-2"
                  />
                }
              >
                <MenuItem icon={KeyRound} onSelect={() => setRenewing(person.name)}>
                  {TEXT.newPassword}
                </MenuItem>
                <MenuItem danger icon={UserMinus} onSelect={() => setRemoving(person.name)}>
                  {TEXT.removeButton}
                </MenuItem>
              </Menu>
            )}
          </SettingRow>
        ))}
      </SettingGroup>
      {adding && (
        <PersonDialog
          person={null}
          working={people.working}
          onClose={() => setAdding(false)}
          onSave={(name, password) => people.change(() => addPerson(name, password), TEXT.notAdded)}
        />
      )}
      {renewing !== null && (
        <PersonDialog
          person={renewing}
          working={people.working}
          onClose={() => setRenewing(null)}
          onSave={(name, password) =>
            people.change(async () => {
              await setPassword(name, password)
              return listPeople()
            }, TEXT.passwordNotSet)
          }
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
