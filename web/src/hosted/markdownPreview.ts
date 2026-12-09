import MarkdownIt from 'markdown-it'

const markdown = new MarkdownIt({ html: false, linkify: false, maxNesting: 16 })
markdown.renderer.rules.link_open = () => ''
markdown.renderer.rules.link_close = () => ''
markdown.renderer.rules.image = (tokens, index, options, env, renderer) =>
  markdown.utils.escapeHtml(renderer.renderInlineAsText(tokens[index].children ?? [], options, env))

export function renderMarkdown(source: string): string {
  return markdown.render(source)
}
