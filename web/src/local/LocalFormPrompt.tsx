import { useEffect, useRef, useState } from 'react'
import type { FormEvent } from 'react'

import { formContent } from '../hosted/formProjection'
import type { FormDecision, FormField, FormRequest } from '../hosted/formProjection'
import { SecretFormField } from '../hosted/SecretFormField'
import { replyError } from './api'
import { STRINGS } from '../strings'

export function LocalFormPrompt({ sessionId, pending }: { sessionId: string; pending: FormRequest }) {
  const [fields, setFields] = useState<FormField[] | null>(null)
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  const locked = useRef(false)

  useEffect(() => {
    let cancelled = false
    const api = window.acpcLocal
    if (api?.form === undefined) {
      setNotice(STRINGS.errors.local.typedFormsUnavailable)
      return
    }
    setFields(null)
    setNotice('')
    void api.form(sessionId, pending.id).then((reply) => {
      if (cancelled) return
      if (reply.status === 200 && reply.data !== null && Array.isArray(reply.data.fields)) setFields(reply.data.fields)
      else if (reply.status === 404) setNotice(STRINGS.chat.forms.unavailable)
      else setNotice(replyError(reply, STRINGS.chat.forms.loadFailed))
    }).catch(() => {
      if (!cancelled) setNotice(STRINGS.chat.forms.loadFailed)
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
        setNotice(reply.status === 404 ? STRINGS.chat.forms.unavailableOrResolved : replyError(reply, STRINGS.chat.forms.submitAnswerFailed))
      } else {
        setNotice('')
      }
    } catch {
      locked.current = false
      setNotice(STRINGS.chat.forms.submitAnswerFailed)
    } finally {
      setBusy(false)
    }
  }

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
      {fields === null ? (
        notice === '' ? <p className="loading-state" role="status">{STRINGS.chat.forms.loading}</p> : null
      ) : (
        <form autoComplete="off" onSubmit={submit}>
          <fieldset className="secret-form-fields" disabled={busy}>
            {fields.map((field) => <SecretFormField key={field.name} field={field} />)}
            <div className="permission-options">
              <button type="submit">{STRINGS.chat.forms.submitAnswers}</button>
              <button type="button" className="quiet-button" onClick={() => void decide({ action: 'decline' })}>{STRINGS.chat.forms.declineForm}</button>
              <button type="button" className="quiet-button" onClick={() => void decide({ action: 'cancel' })}>{STRINGS.chat.forms.cancelForm}</button>
            </div>
          </fieldset>
        </form>
      )}
      {notice !== '' && <p role="status" className="secret-form-notice">{notice}</p>}
    </article>
  )
}
