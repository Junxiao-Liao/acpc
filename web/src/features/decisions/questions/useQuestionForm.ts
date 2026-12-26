import { useCallback, useEffect, useRef, useState } from 'react'

import { STRINGS } from '../../../strings'
import type { PermissionStatus } from '../approvals/permissions'
import { answerTooLong, type FormDecision } from './questionAnswers'
import type { FormField } from './questionFields'

const TEXT = STRINGS.chat.forms

export type LoadedForm =
  | { kind: 'fields'; fields: FormField[] }
  | { kind: 'unavailable' }
  | { kind: 'failed'; message: string }
  | { kind: 'silent' }

export type SentAnswer =
  | { kind: 'resolved' }
  | { kind: 'unavailable' }
  | { kind: 'invalid' }
  | { kind: 'failed'; message: string }
  | { kind: 'silent' }

export function answerOfStatus(status: PermissionStatus | undefined): SentAnswer {
  if (status === 'resolved' || status === 'already_resolved') return { kind: 'resolved' }
  return { kind: status === 'unknown' ? 'unavailable' : 'invalid' }
}

export type QuestionSource = {
  load: (id: string, signal: AbortSignal) => Promise<LoadedForm>
  decide: (id: string, decision: FormDecision, signal: AbortSignal) => Promise<SentAnswer>
}

type FormState = {
  stage: 'loading' | 'open' | 'sending' | 'sent' | 'unusable'
  fields: readonly FormField[]
  notice?: string
}

const LOADING: FormState = { stage: 'loading', fields: [] }

function afterLoading(loaded: LoadedForm): FormState {
  switch (loaded.kind) {
    case 'fields':
      return { stage: 'open', fields: loaded.fields }
    case 'unavailable':
      return { stage: 'unusable', fields: [], notice: TEXT.unavailable }
    case 'failed':
      return { stage: 'unusable', fields: [], notice: loaded.message }
    case 'silent':
      return LOADING
  }
}

function afterSending(state: FormState, sent: SentAnswer): FormState {
  switch (sent.kind) {
    case 'resolved':
      return { ...state, stage: 'sent' }
    case 'unavailable':
      return { ...state, stage: 'unusable', notice: TEXT.unavailable }
    case 'invalid':
      return { ...state, stage: 'open', notice: TEXT.checkFields }
    case 'failed':
      return { ...state, stage: 'open', notice: sent.message }
    case 'silent':
      return { ...state, stage: 'open' }
  }
}

export function useQuestionForm(id: string, { load, decide }: QuestionSource) {
  const [state, setState] = useState<FormState>(LOADING)
  const lifetime = useRef<AbortController | null>(null)
  const sending = useRef(false)

  const open = useCallback(() => {
    lifetime.current?.abort()
    const controller = new AbortController()
    lifetime.current = controller
    sending.current = false
    setState(LOADING)
    void load(id, controller.signal)
      .catch((): LoadedForm => ({ kind: 'failed', message: TEXT.loadFailed }))
      .then((loaded) => {
        if (!controller.signal.aborted) setState(afterLoading(loaded))
      })
  }, [id, load])

  useEffect(() => {
    open()
    return () => lifetime.current?.abort()
  }, [open])

  const send = useCallback(
    async (decision: FormDecision) => {
      const signal = lifetime.current?.signal
      if (signal === undefined || signal.aborted || sending.current) return
      const tooLong = answerTooLong(decision)
      if (tooLong !== undefined) {
        setState((current) => ({ ...current, notice: tooLong }))
        return
      }
      sending.current = true
      setState((current) => ({ ...current, stage: 'sending', notice: undefined }))
      const sent = await decide(id, decision, signal).catch(
        (): SentAnswer => ({ kind: 'failed', message: TEXT.submitFailed }),
      )
      if (signal.aborted) return
      if (sent.kind !== 'resolved') sending.current = false
      setState((current) => afterSending(current, sent))
    },
    [decide, id],
  )

  const showNotice = (notice: string | undefined) => setState((current) => ({ ...current, notice }))

  return { ...state, send, showNotice, reload: open }
}
