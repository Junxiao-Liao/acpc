import { type FormEvent, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { PasswordField } from '../../interface/fields/PasswordField'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import { HostedError, signIn } from '../catalog/api'
import { SignInFrame } from './SignInFrame'
import { useHosted } from './store'

const TEXT = STRINGS.auth

function problemOf(failure: unknown): string {
  if (!(failure instanceof HostedError)) return TEXT.errors.signIn
  if (failure.status === 401) return TEXT.errors.wrongNameOrPassword
  return failure.retryAfterSeconds === null
    ? TEXT.errors.signIn
    : TEXT.errors.tryAgainIn(failure.retryAfterSeconds)
}

export function SignIn() {
  const setIdentity = useHosted((state) => state.setIdentity)
  const [name, setName] = useState('')
  const [password, setPassword] = useState('')
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (pending) return
    setPending(true)
    setError(null)
    try {
      setIdentity(await signIn(name, password))
    } catch (failure) {
      setError(problemOf(failure))
      setPending(false)
    }
  }

  return (
    <SignInFrame title={TEXT.signIn}>
      <form onSubmit={(event) => void submit(event)} className="flex flex-col gap-4">
        <TextField
          label={TEXT.name}
          autoComplete="username"
          autoCapitalize="none"
          spellCheck={false}
          autoFocus
          required
          value={name}
          onChange={(event) => setName(event.currentTarget.value)}
          className="h-11"
        />
        <PasswordField
          label={TEXT.password}
          autoComplete="current-password"
          required
          value={password}
          onChange={(event) => setPassword(event.currentTarget.value)}
          className="h-11"
        />
        <Button type="submit" variant="primary" working={pending} className="mt-2 h-11 w-full">
          {TEXT.signInButton}
        </Button>
        <p role="alert" className="text-center text-danger empty:hidden">
          {error}
        </p>
      </form>
    </SignInFrame>
  )
}
