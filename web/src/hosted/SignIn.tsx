import { useState } from 'react'
import type { FormEvent } from 'react'

import { requestCode, verifyCode, HostedError } from './api'
import { useHosted } from './store'

export function SignIn() {
  const setIdentity = useHosted((state) => state.setIdentity)
  const [email, setEmail] = useState('')
  const [code, setCode] = useState('')
  const [stage, setStage] = useState<'email' | 'code'>('email')
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const sendCode = async (event: FormEvent) => {
    event.preventDefault()
    if (pending) return
    setPending(true)
    setError(null)
    try {
      await requestCode(email)
      setCode('')
      setStage('code')
    } catch {
      setError('Could not send the code.')
    } finally {
      setPending(false)
    }
  }

  const verify = async (event: FormEvent) => {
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
      if (failure instanceof HostedError && failure.status === 401) setError('Invalid or expired code.')
      else setError('Could not verify the code.')
    } finally {
      setPending(false)
    }
  }

  const startOver = () => {
    setCode('')
    setError(null)
    setStage('email')
  }

  return (
    <main className="auth-shell">
      <div className="auth-card">
        <p className="brand-mark">acpc</p>
        <p className="brand-note">Sign in</p>
        {stage === 'email' ? (
          <form onSubmit={sendCode} className="auth-form">
            <label htmlFor="signin-email">Email address</label>
            <input
              id="signin-email"
              type="email"
              autoComplete="email"
              required
              value={email}
              onChange={(event) => setEmail(event.target.value)}
            />
            <button type="submit" disabled={pending}>
              Send code
            </button>
          </form>
        ) : (
          <form onSubmit={verify} className="auth-form">
            <label htmlFor="signin-code">Verification code</label>
            <input
              id="signin-code"
              type="text"
              inputMode="numeric"
              autoComplete="one-time-code"
              maxLength={6}
              required
              value={code}
              onChange={(event) => setCode(event.target.value)}
            />
            <div className="auth-actions">
              <button type="submit" disabled={pending}>
                Verify code
              </button>
              <button type="button" className="quiet-button" onClick={(event) => void sendCode(event)} disabled={pending}>
                Resend code
              </button>
              <button type="button" className="quiet-button" onClick={startOver} disabled={pending}>
                Change email
              </button>
            </div>
          </form>
        )}
        {error !== null && <p role="alert">{error}</p>}
      </div>
    </main>
  )
}
