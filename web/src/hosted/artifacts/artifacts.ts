import { STRINGS } from '../../strings'

export type Artifact = {
  id: string
  label: string
  body: string
  kind: 'html' | 'svg' | 'markdown' | 'mermaid' | 'csv' | 'json' | 'text'
}

const OPENING = /^[ ]{0,3}(`{3,})[ \t]*([a-zA-Z0-9_+.#-]{0,24})[ \t]*$/
const CLOSING = /^[ ]{0,3}(`{3,})[ \t]*$/
const MAX_BODY_BYTES = 64 * 1024
const MAX_ARTIFACTS = 12

function languageLabel(language: string): string {
  if (language === 'html') return STRINGS.chat.artifacts.languages.html
  if (language === 'svg') return STRINGS.chat.artifacts.languages.svg
  if (language === 'javascript' || language === 'js') return STRINGS.chat.artifacts.languages.javascript
  if (language === 'ts' || language === 'typescript') return STRINGS.chat.artifacts.languages.typescript
  if (language === 'mermaid') return STRINGS.chat.artifacts.languages.mermaid
  if (language === 'csv') return STRINGS.chat.artifacts.languages.csv
  if (language === 'json') return STRINGS.chat.artifacts.languages.json
  if (language === 'md' || language === 'markdown') return STRINGS.chat.artifacts.languages.markdown
  if (language === '') return STRINGS.chat.artifacts.languages.code
  return STRINGS.chat.artifacts.languageCode(language)
}

function kindOf(language: string): Artifact['kind'] {
  if (language === 'html') return 'html'
  if (language === 'svg') return 'svg'
  if (language === 'md' || language === 'markdown') return 'markdown'
  if (language === 'mermaid') return 'mermaid'
  if (language === 'csv') return 'csv'
  if (language === 'json') return 'json'
  return 'text'
}

export function extractArtifacts(bubbleId: number, text: string): Artifact[] {
  const artifacts: Artifact[] = []
  const lines = text.split(/\r?\n/)
  const encoder = new TextEncoder()
  let index = 0
  while (index < lines.length && artifacts.length < MAX_ARTIFACTS) {
    const opening = OPENING.exec(lines[index])
    if (opening === null) {
      index += 1
      continue
    }
    const width = opening[1].length
    const language = opening[2].toLowerCase()
    const bodyLines: string[] = []
    let cursor = index + 1
    let closed = false
    while (cursor < lines.length) {
      const closing = CLOSING.exec(lines[cursor])
      if (closing !== null && closing[1].length >= width) {
        closed = true
        break
      }
      bodyLines.push(lines[cursor])
      cursor += 1
    }
    if (!closed) {
      index = cursor + 1
      continue
    }
    index = cursor + 1
    const body = bodyLines.join('\n')
    if (body === '') continue
    if (encoder.encode(body).byteLength > MAX_BODY_BYTES) continue
    const ordinal = artifacts.length + 1
    artifacts.push({
      id: `${bubbleId}-${ordinal}`,
      label: STRINGS.chat.artifacts.label(languageLabel(language), ordinal),
      body,
      kind: kindOf(language),
    })
  }
  return artifacts
}
