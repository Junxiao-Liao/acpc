import { Plus } from 'lucide-react'
import { useState } from 'react'

import { Button } from '../../../interface/actions/Button'
import { TextArea } from '../../../interface/fields/TextArea'
import { useFocusOnMount } from '../../../interface/focus'
import { STRINGS } from '../../../strings'

const TEXT = STRINGS.chat.forms

type NoteProps = { text: string; disabled: boolean; write: (text: string) => void }

function OpenedNote({ text, disabled, write }: NoteProps) {
  const field = useFocusOnMount<HTMLTextAreaElement>()
  return (
    <TextArea
      ref={field}
      label={TEXT.note}
      hideLabel
      placeholder={TEXT.note}
      value={text}
      disabled={disabled}
      autoComplete="off"
      startsWithOneLine
      onChange={(event) => write(event.currentTarget.value)}
    />
  )
}

export function NoteField(props: NoteProps) {
  const [opened, setOpened] = useState(props.text !== '')
  return (
    <div className="pt-2">
      {opened ? (
        <OpenedNote {...props} />
      ) : (
        <Button
          variant="ghost"
          size="small"
          icon={Plus}
          disabled={props.disabled}
          onClick={() => setOpened(true)}
        >
          {TEXT.addNote}
        </Button>
      )}
    </div>
  )
}
