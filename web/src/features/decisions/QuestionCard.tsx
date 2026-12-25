import { type FormEvent, useEffect, useRef, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { classNames } from '../../interface/classNames'
import { STRINGS } from '../../strings'
import { DECISION_BODY, DecisionCard, type DecisionPlace } from './DecisionCard'
import { QuestionField } from './QuestionField'
import {
  type Answers,
  answerTo,
  type FormRequest,
  formContent,
  hasChoices,
  unansweredField,
} from './questionFields'
import { type QuestionSource, useQuestionForm } from './useQuestionForm'

const TEXT = STRINGS.chat.forms

const FIRST_CONTROL = 'textarea, input:not([aria-hidden]), [role=radio], [role=checkbox]'

type QuestionForm = ReturnType<typeof useQuestionForm>

function QuestionSteps({
  asked,
  form,
  warnAboutSecrets,
}: {
  asked: string
  form: QuestionForm
  warnAboutSecrets: boolean
}) {
  const { fields, stage, notice, send, showNotice } = form
  const [answers, setAnswers] = useState<Answers>({})
  const [step, setStep] = useState(0)
  const moved = useRef(false)
  const fieldRef = useRef<HTMLDivElement>(null)
  const field = fields[step]
  const last = step === fields.length - 1
  const busy = stage === 'sending'

  const go = (next: number) => {
    moved.current = true
    showNotice(undefined)
    setStep(next)
  }

  const answer = (name: string, given: readonly string[]) => {
    showNotice(undefined)
    setAnswers({ ...answers, [name]: given })
  }

  useEffect(() => {
    if (!moved.current || step < 0) return
    moved.current = false
    fieldRef.current?.querySelector<HTMLElement>(FIRST_CONTROL)?.focus()
  }, [step])

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (busy) return
    if (field !== undefined && answerTo(field, answers) === undefined) {
      showNotice(TEXT.answerFirst)
      return
    }
    if (!last && fields.length > 0) {
      go(step + 1)
      return
    }
    const missing = unansweredField(fields, answers)
    if (missing >= 0) go(missing)
    else void send({ action: 'accept', content: formContent(fields, answers) })
  }

  return (
    <form autoComplete="off" onSubmit={submit} className="flex min-h-0 flex-col">
      {field !== undefined && (
        <div ref={fieldRef} className={DECISION_BODY}>
          <QuestionField
            key={field.name}
            field={field}
            asked={asked}
            given={answers[field.name] ?? []}
            disabled={busy}
            onChange={(given) => answer(field.name, given)}
          />
          {warnAboutSecrets && !hasChoices(field) && (
            <p className="pt-1.5 text-note text-text-tertiary">{TEXT.credentialWarning}</p>
          )}
        </div>
      )}
      {notice !== undefined && (
        <p role="status" className="shrink-0 px-4 pt-3 text-danger">
          {notice}
        </p>
      )}
      <div className="flex shrink-0 items-center gap-2 px-4 pt-3.5">
        {step > 0 && (
          <Button disabled={busy} onClick={() => go(step - 1)}>
            {TEXT.back}
          </Button>
        )}
        {fields.length > 1 && (
          <span className="px-1 text-meta text-text-tertiary tabular-nums">
            {STRINGS.chat.decisions.position(step + 1, fields.length)}
          </span>
        )}
        <Button
          variant="ghost"
          disabled={busy}
          className="ml-auto"
          onClick={() => void send({ action: 'decline' })}
        >
          {TEXT.declineForm}
        </Button>
        <Button type="submit" variant="primary" working={busy}>
          {last || fields.length === 0 ? TEXT.submitAnswers : TEXT.next}
        </Button>
      </div>
    </form>
  )
}

function QuestionBody({
  asked,
  form,
  warnAboutSecrets,
}: {
  asked: string
  form: QuestionForm
  warnAboutSecrets: boolean
}) {
  if (form.stage === 'loading')
    return (
      <p role="status" className={classNames(DECISION_BODY, 'animate-shimmer text-text-tertiary')}>
        {TEXT.loading}
      </p>
    )
  if (form.stage === 'sent')
    return (
      <p role="status" className={DECISION_BODY}>
        {TEXT.waitingConfirmation}
      </p>
    )
  if (form.stage === 'unusable')
    return (
      <div className={classNames(DECISION_BODY, 'flex flex-col items-start gap-3')}>
        <p role="status" className="text-text-secondary">
          {form.notice}
        </p>
        <Button onClick={form.reload}>{TEXT.reloadForm}</Button>
      </div>
    )
  return <QuestionSteps asked={asked} form={form} warnAboutSecrets={warnAboutSecrets} />
}

export function QuestionCard({
  request,
  place,
  source,
  warnAboutSecrets,
}: {
  request: FormRequest
  place: DecisionPlace
  source: QuestionSource
  warnAboutSecrets: boolean
}) {
  const form = useQuestionForm(request.id, source)
  const open = form.stage === 'open' || form.stage === 'sending'
  return (
    <DecisionCard
      place={place}
      heading={request.message}
      form={
        <QuestionBody asked={request.message} form={form} warnAboutSecrets={warnAboutSecrets} />
      }
      dismiss={
        open
          ? {
              label: TEXT.cancelForm,
              disabled: form.stage === 'sending',
              go: () => void form.send({ action: 'cancel' }),
            }
          : undefined
      }
    />
  )
}
