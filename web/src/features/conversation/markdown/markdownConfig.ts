import MarkdownIt from 'markdown-it'

export type MarkdownItInstance = InstanceType<typeof MarkdownIt>

const MARKDOWN_OPTIONS = { html: false, maxNesting: 16 } as const

export function createMarkdownReader(): MarkdownItInstance {
  const markdown = new MarkdownIt({ ...MARKDOWN_OPTIONS, linkify: true })
  markdown.linkify.set({ fuzzyLink: false, fuzzyEmail: false, fuzzyIP: false })
  return markdown
}

export function createMarkdownPreview(): MarkdownItInstance {
  const markdown = new MarkdownIt(MARKDOWN_OPTIONS)
  markdown.renderer.rules.image = (tokens, index, options, env, renderer) =>
    markdown.utils.escapeHtml(
      renderer.renderInlineAsText(tokens[index].children ?? [], options, env),
    )
  markdown.renderer.rules.link_open = () => ''
  markdown.renderer.rules.link_close = () => ''
  return markdown
}
