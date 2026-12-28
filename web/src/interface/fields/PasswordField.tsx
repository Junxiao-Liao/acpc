import { Eye, EyeOff } from 'lucide-react'
import { type ComponentProps, useState } from 'react'

import { STRINGS } from '../../strings'
import { IconButton } from '../actions/IconButton'
import { TextField } from './TextField'

const TEXT = STRINGS.auth

export function PasswordField(props: Omit<ComponentProps<typeof TextField>, 'type' | 'trailing'>) {
  const [shown, setShown] = useState(false)
  return (
    <TextField
      {...props}
      type={shown ? 'text' : 'password'}
      autoCapitalize="none"
      spellCheck={false}
      trailing={
        <IconButton
          size="small"
          icon={shown ? EyeOff : Eye}
          label={shown ? TEXT.hidePassword : TEXT.showPassword}
          onClick={() => setShown(!shown)}
        />
      }
    />
  )
}
