import { languageName } from '../../features/conversation/markdown/languageNames'

export type ArtifactKind = 'html' | 'svg' | 'markdown' | 'mermaid' | 'csv' | 'json'
export type Artifact = { label: string; body: string; kind: ArtifactKind }

const MAX_BODY_BYTES = 64 * 1024

const KINDS: Record<string, ArtifactKind> = {
  html: 'html',
  svg: 'svg',
  md: 'markdown',
  markdown: 'markdown',
  mermaid: 'mermaid',
  csv: 'csv',
  json: 'json',
}

export function artifactOf(language: string, body: string): Artifact | null {
  const kind = KINDS[language.toLowerCase()]
  if (kind === undefined || body.trim() === '') return null
  if (new TextEncoder().encode(body).byteLength > MAX_BODY_BYTES) return null
  return { label: languageName(language), body, kind }
}
