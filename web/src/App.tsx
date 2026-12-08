import { useEffect, useState } from 'react'

import { session, HostedError } from './hosted/api'
import { SignIn } from './hosted/SignIn'
import { useHosted } from './hosted/store'
import { Workspace } from './hosted/Workspace'

export default function App() {
  const identity = useHosted((state) => state.identity)
  const setIdentity = useHosted((state) => state.setIdentity)
  const [checked, setChecked] = useState(false)
  const [failed, setFailed] = useState(false)
  const [attempt, setAttempt] = useState(0)

  useEffect(() => {
    const controller = new AbortController()
    session(controller.signal).then(
      (current) => {
        if (controller.signal.aborted) return
        setIdentity(current)
        setChecked(true)
        setFailed(false)
      },
      (error: unknown) => {
        if (controller.signal.aborted) return
        setChecked(true)
        setFailed(!(error instanceof HostedError && error.status === 401))
      },
    )
    return () => controller.abort()
  }, [setIdentity, attempt])

  if (!checked) {
    return (
      <main className="auth-shell">
        <p className="brand-mark">acpc</p>
      </main>
    )
  }
  if (failed) {
    return (
      <main className="auth-shell">
        <div className="auth-card">
          <p className="brand-mark">acpc</p>
          <p role="alert">Could not reach the hosted service.</p>
          <button type="button" onClick={() => { setChecked(false); setFailed(false); setAttempt(attempt + 1) }}>
            Retry
          </button>
        </div>
      </main>
    )
  }
  if (identity === null) return <SignIn />
  return <Workspace key={identity.email} />
}
