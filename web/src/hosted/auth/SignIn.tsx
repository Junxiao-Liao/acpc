import { type SyntheticEvent, useState } from 'react'
import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { STRINGS } from '../../strings'
import { HostedError, requestCode, verifyCode } from '../catalog/api'
import { CodeField } from './CodeField'
import { SignInFrame } from './SignInFrame'
import { useHosted } from './store'
import { useResendWait } from './useResendWait'

export function SignIn() {
  const setIdentity = useHosted((state) => state.setIdentity)
  const [email, setEmail] = useState('')
  const [code, setCode] = useState('')
  const [stage, setStage] = useState<'email' | 'code'>('email')
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [wait, startWait] = useResendWait()

  const sendCode = async (event: SyntheticEvent) => {
    event.preventDefault()
    if (pending) return
    setPending(true)
    setError(null)
    try {
      await requestCode(email)
      setCode('')
      setStage('code')
      startWait()
    } catch {
      setError(STRINGS.auth.errors.sendCode)
    } finally {
      setPending(false)
    }
  }

  const verify = async (event: SyntheticEvent) => {
    event.preventDefault()
    if (pending) return
    setPending(true)
    setError(null)
    try {
      const identity = await verifyCode(email, code)
      setCode('')
      setIdentity(identity)
    } catch (failure) {
      setCode('')
      if (failure instanceof HostedError && failure.status === 401)
        setError(STRINGS.auth.errors.invalidOrExpiredCode)
      else setError(STRINGS.auth.errors.verifyCode)
    } finally {
      setPending(false)
    }
  }

  const startOver = () => {
    setCode('')
    setError(null)
    setStage('email')
  }

  const problem = error !== null && (
    <p role="alert" className="mt-3 text-danger">
      {error}
    </p>
  )

  if (stage === 'code')
    return (
      <SignInFrame title={STRINGS.auth.checkEmail}>
        <p className="-mt-5 mb-7 text-center text-text-secondary wrap-anywhere">
          {STRINGS.auth.codeSentTo(email)}
        </p>
        <form onSubmit={(event) => void verify(event)}>
          <CodeField value={code} onChange={setCode} />
          {problem}
          <Button type="submit" variant="primary" working={pending} className="mt-4 h-10 w-full">
            {STRINGS.auth.verifyCode}
          </Button>
          <div className="mt-3 flex justify-center gap-1">
            <Button
              variant="ghost"
              size="small"
              disabled={pending || wait > 0}
              onClick={(event) => void sendCode(event)}
            >
              {wait > 0 ? STRINGS.auth.resendIn(wait) : STRINGS.auth.resendCode}
            </Button>
            <Button variant="ghost" size="small" onClick={startOver} disabled={pending}>
              {STRINGS.auth.changeEmail}
            </Button>
          </div>
        </form>
      </SignInFrame>
    )

  return (
    <SignInFrame title={STRINGS.auth.signIn}>
      <form onSubmit={(event) => void sendCode(event)}>
        <TextField
          label={STRINGS.auth.emailAddress}
          type="email"
          autoComplete="email"
          autoFocus
          required
          value={email}
          onChange={(event) => setEmail(event.currentTarget.value)}
          className="h-10"
        />
        {problem}
        <Button type="submit" variant="primary" working={pending} className="mt-4 h-10 w-full">
          {STRINGS.auth.sendCode}
        </Button>
      </form>
    </SignInFrame>
  )
}
