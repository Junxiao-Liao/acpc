import { Check } from 'lucide-react'
import { type FormEvent, type KeyboardEvent, useEffect, useMemo, useRef, useState } from 'react'

import { Button } from '../../../interface/actions/Button'
import { classNames } from '../../../interface/classNames'
import { coarsePointer } from '../../../interface/focus'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { DECISION_BODY, DecisionCard, type DecisionPlace } from '../DecisionCard'
import { QuestionField } from './QuestionField'
import {
  type Answers,
  answerTo,
  formContent,
  needsAnyAnswer,
  presetAnswers,
  unansweredQuestion,
} from './questionAnswers'
import { type FormRequest, hasChoices, type Question, questionsIn } from './questionFields'
import { type QuestionSource, useQuestionForm } from './useQuestionForm'

const TEXT = STRINGS.chat.forms

const CHOICE = '[role=radio], [role=checkbox]'

const FIRST_CONTROL = 'textarea, input:not([aria-hidden]), [role=radio], [role=checkbox]'

const TYPING_TARGET = 'input, textarea, [contenteditable]:not([contenteditable="false"])'

const STEP_KEYS: Readonly<Record<string, number>> = { ArrowLeft: -1, ArrowRight: 1 }

type QuestionForm = ReturnType<typeof useQuestionForm>

function confirmsAnswer({ key, shiftKey, target, nativeEvent }: KeyboardEvent): boolean {
  if (key !== 'Enter' || !(target instanceof HTMLElement)) return false
  if (target.matches(CHOICE)) return true
  return target.matches('textarea') && !shiftKey && !nativeEvent.isComposing && !coarsePointer()
}

function questionStep(event: KeyboardEvent, count: number): number | undefined {
  const delta = STEP_KEYS[event.key]
  const typing = event.target instanceof HTMLElement && event.target.closest(TYPING_TARGET) !== null
  if (
    delta === undefined ||
    event.defaultPrevented ||
    event.altKey ||
    event.ctrlKey ||
    event.metaKey ||
    count < 2 ||
    typing
  )
    return undefined
  return delta
}

function QuestionStrip({
  questions,
  answers,
  step,
  busy,
  onSelect,
}: {
  questions: readonly Question[]
  answers: Answers
  step: number
  busy: boolean
  onSelect: (index: number) => void
}) {
  return (
    <nav
      aria-label={TEXT.questions}
      className="flex shrink-0 gap-1.5 overflow-x-auto px-4 pt-2 pb-1"
    >
      {questions.map((question, index) => {
        const answered = answerTo(question, answers) !== undefined
        return (
          <button
            key={question.field.name}
            type="button"
            disabled={busy}
            aria-label={TEXT.questionAt(index + 1, answered)}
            aria-current={index === step ? 'step' : undefined}
            onClick={() => onSelect(index)}
            className={classNames(
              'flex size-6 shrink-0 items-center justify-center rounded-control border text-meta tabular-nums transition-colors',
              index === step
                ? 'border-accent bg-accent font-bold text-on-accent'
                : answered
                  ? 'border-accent bg-accent-soft font-semibold text-accent hover:bg-surface-hover'
                  : 'border-border-strong text-text-tertiary hover:bg-surface-hover hover:text-text',
            )}
          >
            {answered && index !== step ? <Icon icon={Check} size="small" /> : index + 1}
          </button>
        )
      })}
    </nav>
  )
}

function QuestionButtons({
  step,
  count,
  busy,
  onBack,
  onDecline,
}: {
  step: number
  count: number
  busy: boolean
  onBack: () => void
  onDecline: () => void
}) {
  return (
    <div className="flex shrink-0 items-center gap-2 px-4 pt-2.5">
      <Button type="submit" variant="primary" working={busy}>
        {step >= count - 1 ? TEXT.submitAnswers : TEXT.next}
      </Button>
      {step > 0 && (
        <Button disabled={busy} onClick={onBack}>
          {TEXT.back}
        </Button>
      )}
      <Button disabled={busy} onClick={onDecline}>
        {TEXT.declineForm}
      </Button>
      {count > 1 && (
        <span className="ml-auto px-1 text-meta text-text-tertiary tabular-nums">
          {STRINGS.chat.decisions.position(step + 1, count)}
        </span>
      )}
    </div>
  )
}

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
  const questions = useMemo(() => questionsIn(fields), [fields])
  const [answers, setAnswers] = useState<Answers>(() => presetAnswers(fields))
  const [step, setStep] = useState(0)
  const moved = useRef(false)
  const fieldRef = useRef<HTMLDivElement>(null)
  const question = questions[step]
  const last = step === questions.length - 1
  const busy = stage === 'sending'

  const go = (next: number) => {
    moved.current = true
    showNotice(undefined)
    setStep(next)
  }

  const answer = (given: Answers) => {
    showNotice(undefined)
    setAnswers((known) => ({ ...known, ...given }))
  }

  useEffect(() => {
    if (!moved.current || step < 0) return
    moved.current = false
    fieldRef.current?.querySelector<HTMLElement>(FIRST_CONTROL)?.focus()
  }, [step])

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (busy) return
    const nothingSaid = last && needsAnyAnswer(questions, answers)
    if (question !== undefined && (nothingSaid || answerTo(question, answers) === undefined)) {
      showNotice(TEXT.answerFirst)
      return
    }
    if (!last && questions.length > 0) {
      go(step + 1)
      return
    }
    const missing = unansweredQuestion(questions, answers)
    if (missing >= 0) go(missing)
    else void send({ action: 'accept', content: formContent(questions, answers) })
  }

  const onKeyDown = (event: KeyboardEvent<HTMLFormElement>) => {
    const delta = questionStep(event, questions.length)
    if (delta !== undefined) {
      event.preventDefault()
      const next = Math.min(questions.length - 1, Math.max(0, step + delta))
      if (next !== step) go(next)
      return
    }
    if (!confirmsAnswer(event)) return
    event.preventDefault()
    event.currentTarget.requestSubmit()
  }

  return (
    <form
      autoComplete="off"
      onSubmit={submit}
      onKeyDown={onKeyDown}
      className="flex min-h-0 flex-col"
    >
      {questions.length > 1 && (
        <QuestionStrip
          questions={questions}
          answers={answers}
          step={step}
          busy={busy}
          onSelect={go}
        />
      )}
      {question !== undefined && (
        <div
          ref={fieldRef}
          className={classNames(DECISION_BODY, 'scroll-py-2 pb-1', questions.length > 1 && 'pt-1')}
        >
          <QuestionField
            key={question.field.name}
            question={question}
            asked={asked}
            answers={answers}
            disabled={busy}
            onAnswer={answer}
          />
          {warnAboutSecrets && !hasChoices(question.field) && (
            <p className="pt-1.5 text-note text-text-tertiary">{TEXT.credentialWarning}</p>
          )}
        </div>
      )}
      {notice !== undefined && (
        <p role="status" className="shrink-0 px-4 pt-3 text-danger">
          {notice}
        </p>
      )}
      <QuestionButtons
        step={step}
        count={questions.length}
        busy={busy}
        onBack={() => go(step - 1)}
        onDecline={() => void send({ action: 'decline' })}
      />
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
