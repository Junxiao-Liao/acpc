import { type FormEvent, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { PasswordField } from '../../interface/fields/PasswordField'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import type { RemoteAccount } from '../api'

const TEXT = STRINGS.remoteControl
const FAILED = STRINGS.errors.local.connectRemoteBridge

type Way = 'password' | 'token'

export function RemoteSignInForm({
  account,
  problem,
  onSignedIn,
}: {
  account: RemoteAccount
  problem?: string
  onSignedIn: () => Promise<string | null>
}) {
  const api = window.acpcLocal
  const [way, setWay] = useState<Way>('password')
  const [address, setAddress] = useState(account.address)
  const [name, setName] = useState(account.name)
  const [password, setPassword] = useState('')
  const [token, setToken] = useState('')
  const [working, setWorking] = useState(false)
  const [error, setError] = useState(problem ?? null)

  const request = () =>
    way === 'token'
      ? api?.signInRemoteByToken(address, token)
      : api?.signInRemote(address, name, password)
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (working) return
    setWorking(true)
    setError(null)
    try {
      const answer = await request()
      setError(answer?.ok === true ? await onSignedIn() : (answer?.error ?? FAILED))
    } catch {
      setError(FAILED)
    } finally {
      setWorking(false)
    }
  }
  const change = (next: Way) => () => {
    setError(null)
    setWay(next)
  }

  return (
    <form onSubmit={(event) => void submit(event)} className="flex flex-col gap-4 pb-2">
      <TextField
        label={TEXT.address}
        inputMode="url"
        autoCapitalize="none"
        spellCheck={false}
        value={address}
        placeholder={TEXT.addressExample}
        onChange={(event) => setAddress(event.currentTarget.value)}
        required
      />
      {way === 'password' ? (
        <>
          <TextField
            label={TEXT.account}
            autoComplete="username"
            autoCapitalize="none"
            spellCheck={false}
            value={name}
            onChange={(event) => setName(event.currentTarget.value)}
            required
          />
          <PasswordField
            label={TEXT.password}
            autoComplete="current-password"
            value={password}
            onChange={(event) => setPassword(event.currentTarget.value)}
            required
          />
        </>
      ) : (
        <TextField
          label={TEXT.token}
          type="password"
          autoComplete="off"
          value={token}
          onChange={(event) => setToken(event.currentTarget.value)}
          required
        />
      )}
      <p role="alert" className="text-danger empty:hidden">
        {error}
      </p>
      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        <Button
          variant="ghost"
          size="small"
          disabled={working}
          className="-ml-2.5"
          onClick={change(way === 'password' ? 'token' : 'password')}
        >
          {way === 'password' ? TEXT.useToken : TEXT.usePassword}
        </Button>
        <Button type="submit" variant="primary" working={working}>
          {way === 'password' ? TEXT.signIn : TEXT.connect}
        </Button>
      </div>
    </form>
  )
}
