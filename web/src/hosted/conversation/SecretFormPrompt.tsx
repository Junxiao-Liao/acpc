import { useCallback } from 'react'
import type {
  FormPromptDecisionResult,
  FormPromptLoadResult,
} from '../../features/conversation/FormPrompt'
import { FormPrompt } from '../../features/conversation/FormPrompt'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import {
  fetchSecretForm,
  fetchWorkForm,
  HostedError,
  resolveSecretForm,
  resolveWorkForm,
} from '../catalog/api'
import type { FormDecision, FormRequest } from '../projection/formProjection'

function formErrorResult(
  error: unknown,
  setIdentity: (identity: null) => void,
  fallbackMessage: string,
): FormPromptLoadResult & FormPromptDecisionResult {
  if (error instanceof HostedError && error.status === 401) {
    setIdentity(null)
    return { kind: 'silent' }
  }
  if (error instanceof HostedError && error.status === 404) return { kind: 'unavailable' }
  return { kind: 'failed', message: fallbackMessage }
}

export function SecretFormPrompt({
  chatId,
  pending,
  kind = 'secret',
}: {
  chatId: string
  pending: FormRequest
  kind?: 'secret' | 'work'
}) {
  const setIdentity = useHosted((state) => state.setIdentity)

  const load = useCallback(
    async (signal: AbortSignal): Promise<FormPromptLoadResult> => {
      const fetchForm = kind === 'work' ? fetchWorkForm : fetchSecretForm
      try {
        const { card, fields } = await fetchForm(chatId, pending.id, signal)
        if (card.decision_id === pending.id) return { kind: 'fields', fields }
        return { kind: 'failed', message: STRINGS.chat.forms.loadFailed }
      } catch (error) {
        return formErrorResult(error, setIdentity, STRINGS.chat.forms.loadFailed)
      }
    },
    [chatId, kind, pending.id, setIdentity],
  )

  const decide = useCallback(
    async (decision: FormDecision, signal: AbortSignal): Promise<FormPromptDecisionResult> => {
      const resolve = kind === 'work' ? resolveWorkForm : resolveSecretForm
      try {
        const { status } = await resolve(chatId, pending.id, decision, signal)
        if (status === 'resolved' || status === 'already_resolved') return { kind: 'resolved' }
        if (status === 'unknown') return { kind: 'unavailable' }
        return { kind: 'invalid' }
      } catch (error) {
        return formErrorResult(error, setIdentity, STRINGS.chat.forms.submitFailed)
      }
    },
    [chatId, kind, pending.id, setIdentity],
  )

  return (
    <FormPrompt
      pending={pending}
      load={load}
      decide={decide}
      confirmResolved
      allowReload
      credentialWarning
    />
  )
}
