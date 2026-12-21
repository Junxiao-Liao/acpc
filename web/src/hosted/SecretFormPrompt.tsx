import { useCallback, useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { fetchSecretForm, fetchWorkForm, resolveSecretForm, resolveWorkForm, HostedError } from './api'
import { SecretFormField } from './SecretFormField'
import { formContent } from './formProjection'
import type { FormDecision, FormField, FormRequest } from './formProjection'
import { useHosted } from './store'
import { STRINGS } from '../strings'

export function SecretFormPrompt({ chatId, pending, kind = 'secret' }: { chatId: string; pending: FormRequest; kind?: 'secret' | 'work' }) {
  const setIdentity = useHosted((state) => state.setIdentity)
  const [fields, setFields] = useState<FormField[] | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [unavailable, setUnavailable] = useState(false)
  const [busy, setBusy] = useState(false)
  const [awaitingConfirmation, setAwaitingConfirmation] = useState(false)
  const [reload, setReload] = useState(0)
  const locked = useRef(false)
  const lifetimeRef = useRef<AbortController | null>(null)

  useEffect(() => {
    const controller = new AbortController()
    lifetimeRef.current = controller
    setFields(null)
    setNotice(null)
    setUnavailable(false)
    const load = kind === 'work' ? fetchWorkForm : fetchSecretForm
    load(chatId, pending.id, controller.signal)
      .then(({ card, fields: loaded }) => {
        if (controller.signal.aborted) return
        if (card.decision_id === pending.id) setFields(loaded)
        else setNotice(STRINGS.chat.forms.loadFailed)
      })
      .catch((error: unknown) => {
        if (controller.signal.aborted) return
        if (error instanceof HostedError && error.status === 401) {
          setIdentity(null)
          return
        }
        if (error instanceof HostedError && error.status === 404) {
          setUnavailable(true)
          setNotice(STRINGS.chat.forms.unavailable)
        } else {
          setNotice(STRINGS.chat.forms.loadFailed)
        }
      })
    return () => {
      lifetimeRef.current = null
      controller.abort()
    }
  }, [chatId, pending.id, reload, setIdentity, kind])

  const decide = useCallback(
    async (decision: FormDecision): Promise<void> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || locked.current) return
      locked.current = true
      setBusy(true)
      setNotice(null)
      try {
        const resolve = kind === 'work' ? resolveWorkForm : resolveSecretForm
        const { status } = await resolve(chatId, pending.id, decision, signal)
        if (signal.aborted) return
        if (status === 'resolved' || status === 'already_resolved') {
          setAwaitingConfirmation(true)
          return
        }
        locked.current = false
        setBusy(false)
        if (status === 'unknown') {
          setUnavailable(true)
          setNotice(STRINGS.chat.forms.unavailable)
        } else {
          setNotice(STRINGS.chat.forms.checkFields)
        }
      } catch (error) {
        if (signal.aborted) return
        locked.current = false
        setBusy(false)
        if (error instanceof HostedError && error.status === 401) {
          setIdentity(null)
        } else if (error instanceof HostedError && error.status === 404) {
          setUnavailable(true)
          setNotice(STRINGS.chat.forms.unavailable)
        } else {
          setNotice(STRINGS.chat.forms.submitFailed)
        }
      }
    },
    [chatId, pending.id, setIdentity, kind],
  )

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (fields === null) return
    const content = formContent(fields, new FormData(event.currentTarget))
    if (content === null) {
      setNotice(STRINGS.chat.forms.checkFields)
      return
    }
    void decide({ action: 'accept', content })
  }

  return (
    <article className="permission-prompt secret-form">
      <p className="secret-form-hint">{STRINGS.chat.forms.credentialWarning}</p>
      {!awaitingConfirmation && (unavailable || (fields === null && notice !== null)) ? (
        <div className="permission-options">
          <button type="button" className="quiet-button" onClick={() => setReload((current) => current + 1)}>
            {STRINGS.chat.forms.reloadForm}
          </button>
        </div>
      ) : awaitingConfirmation ? (
        <p role="status">{STRINGS.chat.forms.waitingConfirmation}</p>
      ) : fields === null ? (
        notice === null ? <p className="loading-state" role="status">{STRINGS.chat.forms.loading}</p> : null
      ) : (
        <form autoComplete="off" onSubmit={submit}>
          <fieldset className="secret-form-fields" disabled={busy}>
            {fields.map((field) => (
              <SecretFormField key={field.name} field={field} />
            ))}
            <div className="permission-options">
              <button type="submit">{STRINGS.chat.forms.submitAnswers}</button>
              <button type="button" className="quiet-button" onClick={() => void decide({ action: 'decline' })}>
                {STRINGS.chat.forms.declineForm}
              </button>
              <button type="button" className="quiet-button" onClick={() => void decide({ action: 'cancel' })}>
                {STRINGS.chat.forms.cancelForm}
              </button>
            </div>
          </fieldset>
        </form>
      )}
      {notice !== null && <p role="status" className="secret-form-notice">{notice}</p>}
    </article>
  )
}
