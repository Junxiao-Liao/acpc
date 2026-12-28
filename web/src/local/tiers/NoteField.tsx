import { useState } from 'react'

import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'

const TEXT = STRINGS.tiers
const MOST_CHARACTERS = 300

export function NoteField({
  name,
  note,
  onChange,
}: {
  name: string
  note: string | null
  onChange: (note: string | null) => void
}) {
  const [typed, setTyped] = useState<string | null>(null)
  const text = typed ?? note ?? ''
  const finish = () => {
    const next = text.trim() === '' ? null : text.trim()
    if (next !== note) onChange(next)
    setTyped(null)
  }
  return (
    <TextField
      hideLabel
      label={TEXT.noteOf(name)}
      placeholder={TEXT.noteExample}
      maxLength={MOST_CHARACTERS}
      value={text}
      onChange={(event) => setTyped(event.currentTarget.value)}
      onBlur={finish}
      onKeyDown={(event) => {
        if (event.key === 'Enter') finish()
      }}
    />
  )
}
