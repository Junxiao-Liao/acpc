import MarkdownIt from 'markdown-it'

export type MarkdownOptions = {
  allowLinks: boolean
}

export type MarkdownItInstance = InstanceType<typeof MarkdownIt>

export function createMarkdownIt({ allowLinks }: MarkdownOptions): MarkdownItInstance {
  const markdown = new MarkdownIt({ html: false, linkify: false, maxNesting: 16 })
  markdown.renderer.rules.image = (tokens, index, options, env, renderer) =>
    markdown.utils.escapeHtml(
      renderer.renderInlineAsText(tokens[index].children ?? [], options, env),
    )
  if (!allowLinks) {
    markdown.renderer.rules.link_open = () => ''
    markdown.renderer.rules.link_close = () => ''
  }
  return markdown
}
