import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { formContent } from '../hosted/formProjection'
import type { FormDecision, FormField, FormRequest } from '../hosted/formProjection'
import { SecretFormField } from '../hosted/SecretFormField'
import { replyError } from './api'

export function LocalFormPrompt({ sessionId, pending }: { sessionId: string; pending: FormRequest }) {
  const [fields, setFields] = useState<FormField[] | null>(null)
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  const locked = useRef(false)

  useEffect(() => {
    let cancelled = false
    const api = window.acpcLocal
    if (api?.form === undefined) {
      setNotice('Typed forms are unavailable on this local host.')
      return
    }
    setFields(null)
    setNotice('')
    void api.form(sessionId, pending.id).then((reply) => {
      if (cancelled) return
      if (reply.status === 200 && reply.data !== null && Array.isArray(reply.data.fields)) setFields(reply.data.fields)
      else if (reply.status === 404) setNotice('This form is no longer available.')
      else setNotice(replyError(reply, 'Could not load this form.'))
    }).catch(() => {
      if (!cancelled) setNotice('Could not load this form.')
    })
    return () => {
      cancelled = true
    }
  }, [pending.id, sessionId])

  const decide = async (decision: FormDecision) => {
    const api = window.acpcLocal
    if (api === undefined || locked.current) return
    locked.current = true
    setBusy(true)
    try {
      const reply = await api.resolveForm(sessionId, pending.id, decision)
      if (reply.status < 200 || reply.status >= 300) {
        locked.current = false
        setNotice(reply.status === 404 ? 'This form is no longer available or was resolved elsewhere.' : replyError(reply, 'Could not submit the form answer.'))
      } else {
        setNotice('')
      }
    } catch {
      locked.current = false
      setNotice('Could not submit the form answer.')
    } finally {
      setBusy(false)
    }
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    if (fields === null) return
    const content = formContent(fields, new FormData(event.currentTarget))
    if (content === null) {
      setNotice('Check the form fields and try again.')
      return
    }
    void decide({ action: 'accept', content })
  }

  return (
    <article className="permission-prompt secret-form">
      {fields === null ? (
        notice === '' ? <p className="loading-state" role="status">Loading form.</p> : null
      ) : (
        <form autoComplete="off" onSubmit={submit}>
          <fieldset className="secret-form-fields" disabled={busy}>
            {fields.map((field) => <SecretFormField key={field.name} field={field} />)}
            <div className="permission-options">
              <button type="submit">Submit answers</button>
              <button type="button" className="quiet-button" onClick={() => void decide({ action: 'decline' })}>Decline form</button>
              <button type="button" className="quiet-button" onClick={() => void decide({ action: 'cancel' })}>Cancel form</button>
            </div>
          </fieldset>
        </form>
      )}
      {notice !== '' && <p role="status" className="secret-form-notice">{notice}</p>}
    </article>
  )
}
