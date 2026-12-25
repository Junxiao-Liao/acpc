import { createMarkdownPreview } from '../../features/conversation/markdown/markdownConfig'

const markdown = createMarkdownPreview()

export function renderMarkdown(source: string): string {
  return markdown.render(source)
}
