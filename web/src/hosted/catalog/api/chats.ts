import type {
  HistoryPage,
  Project,
  ProjectFile,
  ProjectFileEntry,
  RemoteWorkSummary,
  SecretSummary,
  SessionEvent,
  TargetsResponse,
} from '../../types'
import { conversationPath, request } from './client'

export function fetchEvents(
  selection: { kind: 'cloud' | 'secret' | 'work'; id: string },
  afterSeq: number,
  signal?: AbortSignal,
): Promise<SessionEvent[]> {
  return request<SessionEvent[]>(`${conversationPath(selection)}/events?after_seq=${afterSeq}`, {
    signal,
  })
}

type SavedKind = 'cloud' | 'work'

function historyPath(kind: SavedKind, id: string): string {
  const page = kind === 'cloud' ? 'history' : 'snapshot'
  return `${conversationPath({ kind, id })}/${page}`
}

export function fetchNewestPage(
  kind: SavedKind,
  id: string,
  signal: AbortSignal,
): Promise<HistoryPage> {
  return request<HistoryPage>(historyPath(kind, id), { signal })
}

export function fetchOlderPage(
  kind: SavedKind,
  id: string,
  before: number,
  signal: AbortSignal,
): Promise<HistoryPage> {
  return request<HistoryPage>(`${historyPath(kind, id)}?before=${before}`, { signal })
}

export function fetchChatTargets(id: string, signal?: AbortSignal): Promise<TargetsResponse> {
  return request<TargetsResponse>(`/api/cloud/chats/${encodeURIComponent(id)}/targets`, { signal })
}

export function fetchCloudTargets(signal?: AbortSignal): Promise<TargetsResponse> {
  return request<TargetsResponse>('/api/cloud/targets', { signal })
}

export function switchCloudChat(
  id: string,
  harness: string,
  model?: string,
  signal?: AbortSignal,
): Promise<SessionEvent[]> {
  return request<SessionEvent[]>(`/api/cloud/chats/${encodeURIComponent(id)}/switch`, {
    method: 'POST',
    body: model ? { harness, model } : { harness },
    signal,
  })
}

export function closeSecret(id: string, signal?: AbortSignal): Promise<unknown> {
  return request(`/api/secret-chats/${encodeURIComponent(id)}`, { method: 'DELETE', signal })
}

export function createProject(
  title: string,
  instructions: string,
  defaults?: { default_harness?: string; default_model?: string },
  signal?: AbortSignal,
): Promise<Project> {
  const body: Record<string, unknown> = { title, instructions }
  if (defaults?.default_harness) body.default_harness = defaults.default_harness
  if (defaults?.default_model) body.default_model = defaults.default_model
  return request<Project>('/api/cloud/projects', { method: 'POST', body, signal })
}

export function updateProject(
  id: string,
  patch: { instructions?: string; default_harness?: string; default_model?: string },
  signal?: AbortSignal,
): Promise<Project> {
  return request<Project>(`/api/cloud/projects/${encodeURIComponent(id)}`, {
    method: 'PATCH',
    body: patch,
    signal,
  })
}

export function listProjectFiles(id: string, signal?: AbortSignal): Promise<ProjectFileEntry[]> {
  return request<ProjectFileEntry[]>(`/api/cloud/projects/${encodeURIComponent(id)}/files`, {
    signal,
  })
}

const projectFilePath = (projectId: string, fileId: string): string =>
  `/api/cloud/projects/${encodeURIComponent(projectId)}/files/${encodeURIComponent(fileId)}`

export function fetchProjectFile(
  projectId: string,
  fileId: string,
  signal?: AbortSignal,
): Promise<ProjectFile> {
  return request<ProjectFile>(projectFilePath(projectId, fileId), { signal })
}

export function addProjectFile(
  id: string,
  name: string,
  content: string,
  signal?: AbortSignal,
): Promise<ProjectFile> {
  return request<ProjectFile>(`/api/cloud/projects/${encodeURIComponent(id)}/files`, {
    method: 'POST',
    body: { name, content },
    signal,
  })
}

export function deleteProjectFile(
  projectId: string,
  fileId: string,
  signal?: AbortSignal,
): Promise<void> {
  return request<void>(projectFilePath(projectId, fileId), { method: 'DELETE', signal })
}

export function createChat(
  title: string,
  projectId: string | null,
  id: string,
  signal?: AbortSignal,
): Promise<{ id: string; title?: string }> {
  return request<{ id: string; title?: string }>('/api/cloud/chats', {
    method: 'POST',
    body: projectId === null ? { title, id } : { title, project_id: projectId, id },
    signal,
  })
}

export function deleteChat(id: string, signal?: AbortSignal): Promise<void> {
  return request<void>(`/api/cloud/chats/${encodeURIComponent(id)}`, { method: 'DELETE', signal })
}

export function deleteProject(id: string, signal?: AbortSignal): Promise<void> {
  return request<void>(`/api/cloud/projects/${encodeURIComponent(id)}`, {
    method: 'DELETE',
    signal,
  })
}

export function createSecret(signal?: AbortSignal): Promise<{ id: string }> {
  return request<{ id: string }>('/api/secret-chats', { method: 'POST', signal })
}

export function listSecrets(signal?: AbortSignal): Promise<SecretSummary[]> {
  return request<SecretSummary[]>('/api/secret-chats', { signal })
}

export function listWorks(signal?: AbortSignal): Promise<RemoteWorkSummary[]> {
  return request<RemoteWorkSummary[]>('/api/works', { signal })
}

export function createHostedWork(title: string, signal?: AbortSignal): Promise<RemoteWorkSummary> {
  return request<RemoteWorkSummary>('/api/works', { method: 'POST', body: { title }, signal })
}

export function closeWork(id: string, signal?: AbortSignal): Promise<void> {
  return request<void>(`/api/works/${encodeURIComponent(id)}`, { method: 'DELETE', signal })
}

export function switchWorkHarness(
  id: string,
  harness: string,
  signal?: AbortSignal,
): Promise<unknown> {
  return request(`/api/works/${encodeURIComponent(id)}/switch`, {
    method: 'POST',
    body: { harness },
    signal,
  })
}
