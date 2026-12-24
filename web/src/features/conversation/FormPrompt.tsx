import type { FormEvent } from 'react'
import { useCallback, useEffect, useRef, useState } from 'react'

import { SecretFormField } from '../../hosted/conversation/SecretFormField'
import type { FormDecision, FormField, FormRequest } from '../../hosted/projection/formProjection'
import { formContent } from '../../hosted/projection/formProjection'
import { STRINGS } from '../../strings'

export type FormPromptLoadResult =
  | { kind: 'fields'; fields: FormField[] }
  | { kind: 'unavailable'; message?: string }
  | { kind: 'failed'; message: string }
  | { kind: 'silent' }

export type FormPromptDecisionResult =
  | { kind: 'resolved' }
  | { kind: 'unavailable'; message?: string }
  | { kind: 'invalid'; message?: string }
  | { kind: 'failed'; message: string }
  | { kind: 'silent' }

type FormPromptProps = {
  pending: FormRequest
  load: (signal: AbortSignal) => Promise<FormPromptLoadResult>
  decide: (decision: FormDecision, signal: AbortSignal) => Promise<FormPromptDecisionResult>
  confirmResolved?: boolean
  allowReload?: boolean
  credentialWarning?: boolean
}

type FormPromptBodyProps = Omit<FormPromptProps, 'pending'> & {
  onReload: () => void
}

function applyDecisionOutcome(
  result: FormPromptDecisionResult,
  confirmResolved: boolean,
  setAwaitingConfirmation: (value: boolean) => void,
  setUnavailable: (value: boolean) => void,
  setNotice: (value: string | null) => void,
): boolean {
  if (result.kind === 'resolved') {
    if (confirmResolved) {
      setAwaitingConfirmation(true)
      return true
    }
    setNotice(null)
    return false
  }
  if (result.kind === 'unavailable') {
    setUnavailable(true)
    setNotice(result.message ?? STRINGS.chat.forms.unavailable)
    return false
  }
  if (result.kind === 'invalid') {
    setNotice(result.message ?? STRINGS.chat.forms.checkFields)
    return false
  }
  if (result.kind === 'failed') setNotice(result.message)
  return false
}

export function FormPrompt(props: FormPromptProps) {
  const [reload, setReload] = useState(0)
  return (
    <FormPromptBody
      key={`${props.pending.id}:${reload}`}
      load={props.load}
      decide={props.decide}
      confirmResolved={props.confirmResolved}
      allowReload={props.allowReload}
      credentialWarning={props.credentialWarning}
      onReload={() => setReload((current) => current + 1)}
    />
  )
}

function FormPromptBody({
  load,
  decide: decideRequest,
  confirmResolved = false,
  allowReload = false,
  credentialWarning = false,
  onReload,
}: FormPromptBodyProps) {
  const [fields, setFields] = useState<FormField[] | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [unavailable, setUnavailable] = useState(false)
  const [busy, setBusy] = useState(false)
  const [awaitingConfirmation, setAwaitingConfirmation] = useState(false)
  const locked = useRef(false)
  const lifetimeRef = useRef<AbortController | null>(null)

  useEffect(() => {
    const controller = new AbortController()
    lifetimeRef.current = controller
    setFields(null)
    setNotice(null)
    setUnavailable(false)
    setAwaitingConfirmation(false)
    locked.current = false
    void load(controller.signal)
      .then((result) => {
        if (controller.signal.aborted) return
        if (result.kind === 'fields') setFields(result.fields)
        else if (result.kind === 'unavailable') {
          setUnavailable(true)
          setNotice(result.message ?? STRINGS.chat.forms.unavailable)
        } else if (result.kind === 'failed') {
          setNotice(result.message)
        }
      })
      .catch(() => {
        if (!controller.signal.aborted) setNotice(STRINGS.chat.forms.loadFailed)
      })
    return () => {
      lifetimeRef.current = null
      controller.abort()
    }
  }, [load])

  const decide = useCallback(
    async (decision: FormDecision) => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || locked.current) return
      locked.current = true
      setBusy(true)
      setNotice(null)
      try {
        const result = await decideRequest(decision, signal)
        if (signal.aborted) return
        const waiting = applyDecisionOutcome(
          result,
          confirmResolved,
          setAwaitingConfirmation,
          setUnavailable,
          setNotice,
        )
        if (waiting) return
        locked.current = false
        setBusy(false)
      } catch {
        if (signal.aborted) return
        locked.current = false
        setBusy(false)
        setNotice(STRINGS.chat.forms.submitFailed)
      }
    },
    [confirmResolved, decideRequest],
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
      {credentialWarning && (
        <p className="secret-form-hint">{STRINGS.chat.forms.credentialWarning}</p>
      )}
      {!awaitingConfirmation &&
      allowReload &&
      (unavailable || (fields === null && notice !== null)) ? (
        <div className="permission-options">
          <button type="button" className="quiet-button" onClick={onReload}>
            {STRINGS.chat.forms.reloadForm}
          </button>
        </div>
      ) : awaitingConfirmation ? (
        <p role="status">{STRINGS.chat.forms.waitingConfirmation}</p>
      ) : fields === null ? (
        notice === null && (
          <p className="loading-state" role="status">
            {STRINGS.chat.forms.loading}
          </p>
        )
      ) : (
        <form autoComplete="off" onSubmit={submit}>
          <fieldset className="secret-form-fields" disabled={busy}>
            {fields.map((field) => (
              <SecretFormField key={field.name} field={field} />
            ))}
            <div className="permission-options">
              <button type="submit">{STRINGS.chat.forms.submitAnswers}</button>
              <button
                type="button"
                className="quiet-button"
                onClick={() => void decide({ action: 'decline' })}
              >
                {STRINGS.chat.forms.declineForm}
              </button>
              <button
                type="button"
                className="quiet-button"
                onClick={() => void decide({ action: 'cancel' })}
              >
                {STRINGS.chat.forms.cancelForm}
              </button>
            </div>
          </fieldset>
        </form>
      )}
      {notice !== null && (
        <p role="status" className="secret-form-notice">
          {notice}
        </p>
      )}
    </article>
  )
}
