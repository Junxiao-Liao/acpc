import { useCallback } from 'react'
import type {
  FormPromptDecisionResult,
  FormPromptLoadResult,
} from '../../features/conversation/FormPrompt'
import { FormPrompt } from '../../features/conversation/FormPrompt'
import type { FormDecision, FormRequest } from '../../hosted/projection/formProjection'
import { STRINGS } from '../../strings'
import { replyError } from '../api'

export function LocalFormPrompt({
  sessionId,
  pending,
}: {
  sessionId: string
  pending: FormRequest
}) {
  const load = useCallback(async (): Promise<FormPromptLoadResult> => {
    const api = window.acpcLocal
    if (api?.form === undefined)
      return { kind: 'failed', message: STRINGS.errors.local.typedFormsUnavailable }
    try {
      const reply = await api.form(sessionId, pending.id)
      if (reply.status === 200 && reply.data !== null && Array.isArray(reply.data.fields)) {
        return { kind: 'fields', fields: reply.data.fields }
      }
      if (reply.status === 404) return { kind: 'unavailable' }
      return { kind: 'failed', message: replyError(reply, STRINGS.chat.forms.loadFailed) }
    } catch {
      return { kind: 'failed', message: STRINGS.chat.forms.loadFailed }
    }
  }, [pending.id, sessionId])

  const decide = useCallback(
    async (decision: FormDecision): Promise<FormPromptDecisionResult> => {
      const api = window.acpcLocal
      if (api === undefined)
        return { kind: 'failed', message: STRINGS.chat.forms.submitAnswerFailed }
      try {
        const reply = await api.resolveForm(sessionId, pending.id, decision)
        if (reply.status >= 200 && reply.status < 300) return { kind: 'resolved' }
        if (reply.status === 404)
          return { kind: 'failed', message: STRINGS.chat.forms.unavailableOrResolved }
        return { kind: 'failed', message: replyError(reply, STRINGS.chat.forms.submitAnswerFailed) }
      } catch {
        return { kind: 'failed', message: STRINGS.chat.forms.submitAnswerFailed }
      }
    },
    [pending.id, sessionId],
  )

  return <FormPrompt pending={pending} load={load} decide={decide} />
}
