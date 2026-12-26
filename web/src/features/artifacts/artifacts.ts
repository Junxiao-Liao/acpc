import { STRINGS } from '../../strings'
import { languageName } from '../conversation/markdown/languageNames'

type ArtifactKind = 'html' | 'svg' | 'markdown' | 'mermaid' | 'csv' | 'json' | 'text'
export type Artifact = { label: string; body: string; kind: ArtifactKind; fileName: string }

const ENDINGS: Record<ArtifactKind, string> = {
  html: 'html',
  svg: 'svg',
  markdown: 'md',
  mermaid: 'mmd',
  csv: 'csv',
  json: 'json',
  text: 'txt',
}

export const LONGEST_SHOWN = 8 * 1024 * 1024

const KINDS: Record<string, ArtifactKind> = {
  html: 'html',
  svg: 'svg',
  md: 'markdown',
  markdown: 'markdown',
  mermaid: 'mermaid',
  csv: 'csv',
  tsv: 'csv',
  json: 'json',
}

const canBeShown = (body: string): boolean => body.length <= LONGEST_SHOWN && body.trim() !== ''

export function artifactOf(language: string, body: string): Artifact | null {
  const kind = KINDS[language.toLowerCase()]
  if (kind === undefined || !canBeShown(body)) return null
  const fileName = `${STRINGS.chat.artifacts.fileName}.${ENDINGS[kind]}`
  return { label: languageName(language), body, kind, fileName }
}

export function fileArtifact(fileName: string, body: string): Artifact {
  const ending = fileName.split('.').at(-1)?.toLowerCase() ?? ''
  const kind = canBeShown(body) ? (KINDS[ending] ?? 'text') : 'text'
  return { label: fileName, body, kind, fileName }
}
