import { createMarkdownIt } from '../../features/conversation/markdownConfig'

const markdown = createMarkdownIt({ allowLinks: false })

export function renderMarkdown(source: string): string {
  return markdown.render(source)
}
