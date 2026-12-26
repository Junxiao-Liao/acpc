import {
  answerOfStatus,
  type QuestionSource,
} from '../../features/decisions/questions/useQuestionForm'
import { STRINGS } from '../../strings'
import { replyError } from '../api'

const TEXT = STRINGS.chat.forms

export const localQuestions = (sessionId: string): QuestionSource => ({
  load: async (id) => {
    const api = window.acpcLocal
    if (api?.form === undefined)
      return { kind: 'failed', message: STRINGS.errors.local.typedFormsUnavailable }
    const reply = await api.form(sessionId, id)
    if (reply.status === 200 && Array.isArray(reply.data?.fields))
      return { kind: 'fields', fields: reply.data.fields }
    if (reply.status === 404) return { kind: 'unavailable' }
    return { kind: 'failed', message: replyError(reply, TEXT.loadFailed) }
  },
  decide: async (id, decision) => {
    const api = window.acpcLocal
    if (api === undefined) return { kind: 'failed', message: TEXT.submitFailed }
    const reply = await api.resolveForm(sessionId, id, decision)
    if (reply.status >= 200 && reply.status < 300) return answerOfStatus(reply.data?.status)
    if (reply.status === 404) return { kind: 'unavailable' }
    return { kind: 'failed', message: replyError(reply, TEXT.submitFailed) }
  },
})
