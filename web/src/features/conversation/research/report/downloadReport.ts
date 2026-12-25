import { STRINGS } from '../../../../strings'

const MAX_NAME_CHARS = 80

export function reportFileName(title: string): string {
  const name = title
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]+/gu, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, MAX_NAME_CHARS)
  return `${name === '' ? STRINGS.research.fileName : name}.md`
}

export function downloadReport(title: string, text: string): void {
  const address = URL.createObjectURL(new Blob([text], { type: 'text/markdown' }))
  const link = document.createElement('a')
  link.href = address
  link.download = reportFileName(title)
  link.click()
  URL.revokeObjectURL(address)
}
