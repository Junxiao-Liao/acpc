import { type FormEvent, useState } from 'react'

import { CodeField } from '../../features/signIn/CodeField'
import { ResendButton } from '../../features/signIn/ResendButton'
import { useResendWait } from '../../features/signIn/useResendWait'
import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import type { RemoteAccount, RemoteAnswer } from '../api'

const TEXT = STRINGS.remoteControl
const FAILED = STRINGS.errors.local.connectRemoteBridge

type Way = 'email' | 'code' | 'token'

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
  const [way, setWay] = useState<Way>('email')
  const [address, setAddress] = useState(account.address)
  const [email, setEmail] = useState(account.email)
  const [code, setCode] = useState('')
  const [token, setToken] = useState('')
  const [working, setWorking] = useState(false)
  const [error, setError] = useState(problem ?? null)
  const [wait, startWait] = useResendWait()

  const attempt = async (
    request: () => Promise<RemoteAnswer> | undefined,
    then: () => Promise<string | null> | null,
  ) => {
    if (working) return
    setWorking(true)
    setError(null)
    try {
      const answer = await request()
      setError(answer?.ok === true ? await then() : (answer?.error ?? FAILED))
    } catch {
      setError(FAILED)
    } finally {
      setCode('')
      setWorking(false)
    }
  }
  const sendCode = () =>
    attempt(
      () => api?.sendRemoteCode(address, email),
      () => {
        setWay('code')
        startWait(60)
        return null
      },
    )
  const verify = (typed: string) =>
    attempt(() => api?.signInRemote(address, email, typed), onSignedIn)
  const checkToken = () => attempt(() => api?.signInRemoteByToken(address, token), onSignedIn)
  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (way !== 'code') void (way === 'token' ? checkToken() : sendCode())
  }
  const change = (next: Way) => () => {
    setError(null)
    setWay(next)
  }

  return (
    <form onSubmit={submit} className="flex flex-col gap-4 pb-2">
      {way === 'code' ? (
        <>
          <p className="text-text-secondary wrap-anywhere">{STRINGS.auth.codeSentTo(email)}</p>
          <CodeField
            value={code}
            onChange={setCode}
            onComplete={(typed) => void verify(typed)}
            disabled={working}
          />
        </>
      ) : (
        <>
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
          {way === 'email' ? (
            <TextField
              label={TEXT.email}
              type="email"
              autoComplete="email"
              value={email}
              onChange={(event) => setEmail(event.currentTarget.value)}
              required
            />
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
        </>
      )}
      <p role="alert" className="text-danger empty:hidden">
        {error}
      </p>
      <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
        {way === 'code' ? (
          <>
            <Button variant="ghost" size="small" disabled={working} onClick={change('email')}>
              {STRINGS.common.actions.back}
            </Button>
            <ResendButton wait={wait} disabled={working} onSend={() => void sendCode()} />
          </>
        ) : (
          <>
            <Button
              variant="ghost"
              size="small"
              disabled={working}
              className="-ml-2.5"
              onClick={change(way === 'email' ? 'token' : 'email')}
            >
              {way === 'email' ? TEXT.useToken : TEXT.useEmail}
            </Button>
            <Button type="submit" variant="primary" working={working}>
              {way === 'email' ? STRINGS.auth.sendCode : TEXT.connect}
            </Button>
          </>
        )}
      </div>
    </form>
  )
}
