import type { ResearchRequest } from '../../../features/conversation/research/researchTypes'
import type {
  PermissionDecision,
  PermissionStatus,
} from '../../../features/decisions/approvals/permissions'
import type { FormDecision } from '../../../features/decisions/questions/questionAnswers'
import type { FormView } from '../../../features/decisions/questions/questionFields'
import type { CloudMessage } from '../../conversation/state/cloudMessages'
import type {
  AttemptPreview,
  ModelSearchResult,
  SessionControls,
  WorkspaceFilesResult,
} from '../../types'
import { HostedError, request } from './client'

export function submitCloud(
  id: string,
  { text, afterSeq, requestId, research }: CloudMessage,
  signal?: AbortSignal,
): Promise<AttemptPreview> {
  return request<AttemptPreview>(`/api/cloud/chats/${encodeURIComponent(id)}/prompts`, {
    method: 'POST',
    body: { text, after_seq: afterSeq, request_id: requestId, research },
    signal,
  })
}

export function fetchAttempt(
  id: string,
  requestId: string,
  signal?: AbortSignal,
): Promise<AttemptPreview> {
  return request<AttemptPreview>(
    `/api/cloud/chats/${encodeURIComponent(id)}/attempt?request_id=${encodeURIComponent(requestId)}`,
    { signal },
  )
}

export async function cancelCloudAttempt(
  id: string,
  attempt: string,
  signal?: AbortSignal,
): Promise<{ requested: boolean }> {
  try {
    await request<void>(
      `/api/cloud/chats/${encodeURIComponent(id)}/attempts/${encodeURIComponent(attempt)}/cancel`,
      { method: 'POST', signal },
    )
  } catch (error) {
    if (!(error instanceof HostedError) || error.status !== 404) throw error
  }
  return { requested: true }
}

export function setCloudEffort(
  id: string,
  thoughtLevel: string,
  signal?: AbortSignal,
): Promise<unknown> {
  return request(`/api/cloud/chats/${encodeURIComponent(id)}/effort`, {
    method: 'POST',
    body: { thought_level: thoughtLevel },
    signal,
  })
}

export function submitSecret(
  id: string,
  text: string,
  research?: ResearchRequest,
  signal?: AbortSignal,
): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/prompts`, {
    method: 'POST',
    body: { text, research },
    signal,
  })
}

function secretFormPath(id: string, decisionId: string): string {
  return `/api/secret-chats/${encodeURIComponent(id)}/forms/${encodeURIComponent(decisionId)}`
}

export function fetchSecretForm(
  id: string,
  decisionId: string,
  signal?: AbortSignal,
): Promise<FormView> {
  return request(secretFormPath(id, decisionId), { signal })
}

export function resolveSecretForm(
  id: string,
  decisionId: string,
  decision: FormDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(secretFormPath(id, decisionId), { method: 'POST', body: decision, signal })
}

export function cancelSecretTurn(
  id: string,
  turnId: string,
  signal?: AbortSignal,
): Promise<{ requested: boolean }> {
  return request(
    `/api/secret-chats/${encodeURIComponent(id)}/turns/${encodeURIComponent(turnId)}/cancel`,
    {
      method: 'POST',
      signal,
    },
  )
}

export function resolveSecretPermission(
  id: string,
  decisionId: string,
  decision: PermissionDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(
    `/api/secret-chats/${encodeURIComponent(id)}/permissions/${encodeURIComponent(decisionId)}`,
    {
      method: 'POST',
      body: { decision },
      signal,
    },
  )
}

export function submitWork(
  id: string,
  text: string,
  research?: ResearchRequest,
  signal?: AbortSignal,
): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/prompts`, {
    method: 'POST',
    body: { text, ...(research === undefined ? {} : { research }) },
    signal,
  })
}

export function cancelWorkTurn(
  id: string,
  turnId: string,
  signal?: AbortSignal,
): Promise<{ requested: boolean }> {
  return request(
    `/api/works/${encodeURIComponent(id)}/turns/${encodeURIComponent(turnId)}/cancel`,
    {
      method: 'POST',
      signal,
    },
  )
}

export function resolveWorkPermission(
  id: string,
  decisionId: string,
  decision: PermissionDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(
    `/api/works/${encodeURIComponent(id)}/permissions/${encodeURIComponent(decisionId)}`,
    {
      method: 'POST',
      body: { decision },
      signal,
    },
  )
}

export function fetchWorkForm(
  id: string,
  decisionId: string,
  signal?: AbortSignal,
): Promise<FormView> {
  return request(`/api/works/${encodeURIComponent(id)}/forms/${encodeURIComponent(decisionId)}`, {
    signal,
  })
}

export function resolveWorkForm(
  id: string,
  decisionId: string,
  decision: FormDecision,
  signal?: AbortSignal,
): Promise<{ status: PermissionStatus }> {
  return request(`/api/works/${encodeURIComponent(id)}/forms/${encodeURIComponent(decisionId)}`, {
    method: 'POST',
    body: decision,
    signal,
  })
}

export function fetchSecretControls(id: string, signal?: AbortSignal): Promise<SessionControls> {
  return request<SessionControls>(`/api/secret-chats/${encodeURIComponent(id)}/controls`, {
    signal,
  })
}

export function searchSecretModels(
  id: string,
  q: string,
  signal?: AbortSignal,
): Promise<ModelSearchResult> {
  return request<ModelSearchResult>(
    `/api/secret-chats/${encodeURIComponent(id)}/models?q=${encodeURIComponent(q)}`,
    { signal },
  )
}

export function setSecretModel(
  id: string,
  modelId: string,
  signal?: AbortSignal,
): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/model`, {
    method: 'POST',
    body: { model_id: modelId },
    signal,
  })
}

export function setSecretEffort(
  id: string,
  thoughtLevel: string,
  signal?: AbortSignal,
): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/effort`, {
    method: 'POST',
    body: { thought_level: thoughtLevel },
    signal,
  })
}

export function setSecretMode(id: string, modeId: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}/mode`, {
    method: 'POST',
    body: { mode_id: modeId },
    signal,
  })
}

export function searchWorkModels(
  id: string,
  q: string,
  signal?: AbortSignal,
): Promise<ModelSearchResult> {
  return request<ModelSearchResult>(
    `/api/works/${encodeURIComponent(id)}/models?q=${encodeURIComponent(q)}`,
    { signal },
  )
}

export function fetchWorkFiles(
  id: string,
  q: string,
  signal?: AbortSignal,
): Promise<WorkspaceFilesResult> {
  return request<WorkspaceFilesResult>(
    `/api/works/${encodeURIComponent(id)}/files?q=${encodeURIComponent(q)}&limit=100`,
    { signal },
  )
}

export function setWorkModel(id: string, modelId: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/model`, {
    method: 'POST',
    body: { model_id: modelId },
    signal,
  })
}

export function setWorkMode(
  id: string,
  modeId: string,
  signal?: AbortSignal,
): Promise<{ persisted?: boolean }> {
  return request(`/api/works/${encodeURIComponent(id)}/mode`, {
    method: 'POST',
    body: { mode_id: modeId },
    signal,
  })
}

export function setWorkEffort(
  id: string,
  thoughtLevel: string,
  signal?: AbortSignal,
): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/effort`, {
    method: 'POST',
    body: { thought_level: thoughtLevel },
    signal,
  })
}
