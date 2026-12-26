import type {
  LoadedForm,
  QuestionSource,
  SentAnswer,
} from '../../features/decisions/questions/useQuestionForm'
import { STRINGS } from '../../strings'
import {
  fetchSecretForm,
  fetchWorkForm,
  HostedError,
  resolveSecretForm,
  resolveWorkForm,
} from '../catalog/api'
import type { Conversation } from '../types'

const TEXT = STRINGS.chat.forms

function problemOf(
  error: unknown,
  signedOut: () => void,
  message: string,
): LoadedForm & SentAnswer {
  if (error instanceof HostedError && error.status === 401) {
    signedOut()
    return { kind: 'silent' }
  }
  if (error instanceof HostedError && error.status === 404) return { kind: 'unavailable' }
  return { kind: 'failed', message }
}

export function hostedQuestions(
  { kind, id: conversationId }: Conversation,
  signedOut: () => void,
): QuestionSource {
  const fetchForm = kind === 'work' ? fetchWorkForm : fetchSecretForm
  const resolveForm = kind === 'work' ? resolveWorkForm : resolveSecretForm
  return {
    load: async (id, signal) => {
      try {
        const { card, fields } = await fetchForm(conversationId, id, signal)
        return card.decision_id === id
          ? { kind: 'fields', fields }
          : { kind: 'failed', message: TEXT.loadFailed }
      } catch (error) {
        return problemOf(error, signedOut, TEXT.loadFailed)
      }
    },
    decide: async (id, decision, signal) => {
      try {
        const { status } = await resolveForm(conversationId, id, decision, signal)
        if (status === 'resolved' || status === 'already_resolved') return { kind: 'resolved' }
        return { kind: status === 'unknown' ? 'unavailable' : 'invalid' }
      } catch (error) {
        return problemOf(error, signedOut, TEXT.submitFailed)
      }
    },
  }
}
