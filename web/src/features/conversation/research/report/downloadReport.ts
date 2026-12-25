import { saveFile } from '../../../../interface/saveFile'
import { STRINGS } from '../../../../strings'

const MAX_NAME_CHARS = 80

function reportFileName(title: string): string {
  const name = title
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, MAX_NAME_CHARS)
  return `${name === '' ? STRINGS.research.fileName : name}.md`
}

export function downloadReport(title: string, text: string): void {
  saveFile(reportFileName(title), text, 'text/markdown')
}
