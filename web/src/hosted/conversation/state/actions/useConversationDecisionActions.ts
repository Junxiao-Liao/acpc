import { useCallback } from 'react'
import type { PermissionDecision } from '../../../../features/decisions/approvals/permissions'
import { STRINGS } from '../../../../strings'
import { useHosted } from '../../../auth/store'
import {
  failureWithReason,
  HostedError,
  resolveSecretPermission,
  resolveWorkPermission,
  searchSecretModels,
  searchWorkModels,
  setSecretEffort,
  setSecretMode,
  setSecretModel,
  setWorkEffort,
  setWorkMode,
  setWorkModel,
} from '../../../catalog/api'
import type { ModelSearchResult } from '../../../types'
import type { ConversationActionContext } from '../conversationActionTypes'

function handlePermissionError(
  error: unknown,
  id: string,
  setIdentity: (identity: null) => void,
  onClosed: (id: string) => void,
  setNotice: (message: string | null) => void,
) {
  if (error instanceof HostedError && error.status === 401) {
    setIdentity(null)
    return
  }
  if (
    error instanceof HostedError &&
    error.status === 404 &&
    useHosted.getState().active?.id === id
  ) {
    onClosed(id)
    return
  }
  setNotice(failureWithReason(STRINGS.errors.hosted.sendApprovalDecision, error))
}

function isResolvableKind(kind: ConversationActionContext['kind']): kind is 'work' | 'secret' {
  return kind === 'work' || kind === 'secret'
}

function decisionStatusNotice(status: string): string {
  return status === 'unknown'
    ? STRINGS.errors.hosted.approvalUnavailable
    : STRINGS.errors.hosted.approvalOptionRejected
}

export function useConversationDecisionActions({
  kind,
  id,
  closed,
  lifetimeRef,
  setIdentity,
  setNotice,
  onClosed,
}: ConversationActionContext) {
  const decidePermission = useCallback(
    async (decisionId: string, decision: PermissionDecision): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || closed || !isResolvableKind(kind)) return false
      try {
        const resolve = kind === 'work' ? resolveWorkPermission : resolveSecretPermission
        const { status } = await resolve(id, decisionId, decision, signal)
        if (signal.aborted) return false
        if (status === 'resolved' || status === 'already_resolved') return true
        setNotice(decisionStatusNotice(status))
        return false
      } catch (error) {
        if (!signal.aborted) handlePermissionError(error, id, setIdentity, onClosed, setNotice)
        return false
      }
    },
    [closed, id, kind, lifetimeRef, onClosed, setIdentity, setNotice],
  )

  const searchModels = useCallback(
    async (query: string): Promise<ModelSearchResult> => {
      const signal = lifetimeRef.current?.signal
      if (kind === 'work') return searchWorkModels(id, query, signal)
      if (kind === 'secret') return searchSecretModels(id, query, signal)
      return {
        guidance: STRINGS.errors.hosted.noModelsReported,
        matches: [],
        total_available: 0,
      }
    },
    [id, kind, lifetimeRef],
  )

  const selectModel = useCallback(
    async (modelId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || (kind !== 'work' && kind !== 'secret'))
        return false
      try {
        if (kind === 'secret') await setSecretModel(id, modelId, signal)
        else await setWorkModel(id, modelId, signal)
        setNotice(null)
        return true
      } catch (error) {
        if (!signal.aborted)
          setNotice(failureWithReason(STRINGS.errors.hosted.changeModelNow, error))
        return false
      }
    },
    [id, kind, lifetimeRef, setNotice],
  )

  const selectEffort = useCallback(
    async (thoughtLevel: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || (kind !== 'work' && kind !== 'secret'))
        return false
      try {
        if (kind === 'secret') await setSecretEffort(id, thoughtLevel, signal)
        else await setWorkEffort(id, thoughtLevel, signal)
        setNotice(null)
        return true
      } catch (error) {
        if (!signal.aborted)
          setNotice(failureWithReason(STRINGS.errors.hosted.changeEffortNow, error))
        return false
      }
    },
    [id, kind, lifetimeRef, setNotice],
  )

  const selectMode = useCallback(
    async (modeId: string): Promise<boolean> => {
      const signal = lifetimeRef.current?.signal
      if (signal === undefined || signal.aborted || (kind !== 'work' && kind !== 'secret'))
        return false
      try {
        if (kind === 'secret') {
          await setSecretMode(id, modeId, signal)
          setNotice(null)
          return true
        }
        const { persisted } = await setWorkMode(id, modeId, signal)
        setNotice(persisted === false ? STRINGS.errors.hosted.modeOnlyForSession : null)
        return true
      } catch (error) {
        if (!signal.aborted)
          setNotice(failureWithReason(STRINGS.errors.hosted.changeExecutionModeNow, error))
        return false
      }
    },
    [id, kind, lifetimeRef, setNotice],
  )

  return { decidePermission, searchModels, selectModel, selectEffort, selectMode }
}
