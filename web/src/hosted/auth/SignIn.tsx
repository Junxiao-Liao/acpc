import { useState } from 'react'

import { CodeField } from '../../features/signIn/CodeField'
import { ResendButton } from '../../features/signIn/ResendButton'
import { useResendWait } from '../../features/signIn/useResendWait'
import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import { HostedError, requestCode, verifyCode } from '../catalog/api'
import { SignInFrame } from './SignInFrame'
import { useHosted } from './store'

const TEXT = STRINGS.auth

function Problem({ text }: { text: string | null }) {
  return (
    <p role="alert" className="mt-3 text-center text-danger empty:hidden">
      {text}
    </p>
  )
}

function tooManyTries(failure: unknown): string | null {
  return failure instanceof HostedError && failure.retryAfterSeconds !== null
    ? TEXT.errors.tryAgainIn(failure.retryAfterSeconds)
    : null
}

export function SignIn() {
  const setIdentity = useHosted((state) => state.setIdentity)
  const [email, setEmail] = useState('')
  const [code, setCode] = useState('')
  const [stage, setStage] = useState<'email' | 'code'>('email')
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [wait, startWait] = useResendWait()

  const attempt = async (work: () => Promise<void>, problem: (failure: unknown) => string) => {
    if (pending) return
    setPending(true)
    setError(null)
    try {
      await work()
    } catch (failure) {
      setError(problem(failure))
    } finally {
      setCode('')
      setPending(false)
    }
  }

  const sendCode = () =>
    attempt(
      async () => {
        const { resend_after_seconds } = await requestCode(email)
        setStage('code')
        startWait(resend_after_seconds)
      },
      (failure) => tooManyTries(failure) ?? TEXT.errors.sendCode,
    )

  const verify = (typed: string) =>
    attempt(
      async () => setIdentity(await verifyCode(email, typed)),
      (failure) =>
        failure instanceof HostedError && failure.status === 401
          ? TEXT.errors.invalidOrExpiredCode
          : (tooManyTries(failure) ?? TEXT.errors.verifyCode),
    )

  if (stage === 'code')
    return (
      <SignInFrame title={TEXT.checkEmail} detail={TEXT.codeSentTo(email)}>
        <form onSubmit={(event) => event.preventDefault()}>
          <CodeField
            value={code}
            onChange={setCode}
            onComplete={(typed) => void verify(typed)}
            disabled={pending}
          />
          <Problem text={error} />
          <div className="mt-6 flex justify-center gap-1">
            <ResendButton wait={wait} disabled={pending} onSend={() => void sendCode()} />
            <Button
              variant="ghost"
              size="small"
              disabled={pending}
              onClick={() => {
                setError(null)
                setStage('email')
              }}
            >
              {TEXT.changeEmail}
            </Button>
          </div>
        </form>
      </SignInFrame>
    )

  return (
    <SignInFrame title={TEXT.signIn}>
      <form
        onSubmit={(event) => {
          event.preventDefault()
          void sendCode()
        }}
        className="flex flex-col gap-3"
      >
        <TextField
          label={TEXT.emailAddress}
          hideLabel
          type="email"
          autoComplete="email"
          placeholder={TEXT.emailAddress}
          autoFocus
          required
          value={email}
          onChange={(event) => setEmail(event.currentTarget.value)}
          className="h-11 text-center"
        />
        <Button type="submit" variant="primary" working={pending} className="h-11 w-full">
          {TEXT.sendCode}
        </Button>
        <Problem text={error} />
      </form>
    </SignInFrame>
  )
}
