import { useCallback, useEffect, useRef, useState } from 'react'

import { purgeDrafts } from './features/conversation/useDraft'
import { SignIn } from './hosted/auth/SignIn'
import { useHosted } from './hosted/auth/store'
import { HostedError, session } from './hosted/catalog/api'
import { Workspace } from './hosted/Workspace'
import { STRINGS } from './strings'

export default function App() {
  const identity = useHosted((state) => state.identity)
  const setIdentity = useHosted((state) => state.setIdentity)
  const [checked, setChecked] = useState(false)
  const [failed, setFailed] = useState(false)
  const bootstrapControllerRef = useRef<AbortController | null>(null)

  useEffect(() => {
    let active = false
    let disposed = false
    const revalidate = () => {
      if (document.visibilityState !== 'visible' || active || disposed) return
      const prior = useHosted.getState().identity
      active = true
      session()
        .then(
          (current) => {
            if (useHosted.getState().identity !== prior || disposed) return
            if (prior === null || prior.email !== current.email) setIdentity(current)
          },
          (error: unknown) => {
            if (useHosted.getState().identity !== prior || disposed) return
            if (error instanceof HostedError && error.status === 401) setIdentity(null)
          },
        )
        .finally(() => {
          active = false
        })
    }
    const visible = () => revalidate()
    document.addEventListener('visibilitychange', visible)
    window.addEventListener('focus', revalidate)
    return () => {
      disposed = true
      document.removeEventListener('visibilitychange', visible)
      window.removeEventListener('focus', revalidate)
    }
  }, [setIdentity])

  const loadSession = useCallback(() => {
    bootstrapControllerRef.current?.abort()
    const controller = new AbortController()
    bootstrapControllerRef.current = controller
    session(controller.signal).then(
      (current) => {
        if (controller.signal.aborted) return
        if (
          useHosted.getState().identity !== null &&
          useHosted.getState().identity?.email !== current.email
        )
          purgeDrafts()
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
  }, [setIdentity])

  useEffect(() => {
    loadSession()
    return () => {
      bootstrapControllerRef.current?.abort()
      bootstrapControllerRef.current = null
    }
  }, [loadSession])

  if (!checked) {
    return (
      <main className="auth-shell">
        <p className="brand-mark">{STRINGS.common.brand}</p>
      </main>
    )
  }
  if (failed) {
    return (
      <main className="auth-shell">
        <div className="auth-card">
          <p className="brand-mark">{STRINGS.common.brand}</p>
          <p role="alert">{STRINGS.auth.errors.hostedServiceUnreachable}</p>
          <button
            type="button"
            onClick={() => {
              setChecked(false)
              setFailed(false)
              loadSession()
            }}
          >
            {STRINGS.common.actions.retry}
          </button>
        </div>
      </main>
    )
  }
  if (identity === null) return <SignIn />
  return <Workspace key={identity.email} />
}
