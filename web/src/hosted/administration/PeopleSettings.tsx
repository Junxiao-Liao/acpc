import { Trash2 } from 'lucide-react'
import { type FormEvent, useState } from 'react'

import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { LoadProblem } from '../../interface/feedback/LoadProblem'
import { TextField } from '../../interface/fields/TextField'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { STRINGS } from '../../strings'
import { addPerson, listPeople, removePerson } from './api'
import { useServerValue } from './useServerValue'

const TEXT = STRINGS.administration.people

export function PeopleSettings() {
  const people = useServerValue(listPeople)
  const [email, setEmail] = useState('')
  const [removing, setRemoving] = useState<string | null>(null)
  if (people.value === null)
    return people.failed ? <LoadProblem text={TEXT.notLoaded} retry={people.load} /> : null

  const add = async (event: FormEvent) => {
    event.preventDefault()
    if (await people.change(() => addPerson(email.trim()), TEXT.notAdded)) setEmail('')
  }
  return (
    <SettingGroup>
      <form onSubmit={(event) => void add(event)} className="flex items-start gap-2 px-4 py-3">
        <div className="min-w-0 flex-1">
          <TextField
            label={TEXT.email}
            hideLabel
            type="email"
            required
            autoComplete="off"
            placeholder={TEXT.emailPlaceholder}
            value={email}
            onChange={(event) => setEmail(event.currentTarget.value)}
          />
        </div>
        <Button type="submit" variant="primary" working={people.working}>
          {TEXT.add}
        </Button>
      </form>
      {people.value.map((person) => (
        <SettingRow
          key={person.email}
          title={person.email}
          detail={person.admin ? TEXT.admin : undefined}
        >
          {!person.admin && (
            <IconButton
              icon={Trash2}
              label={TEXT.remove(person.email)}
              onClick={() => setRemoving(person.email)}
            />
          )}
        </SettingRow>
      ))}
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
    </SettingGroup>
  )
}
