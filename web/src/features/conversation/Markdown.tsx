import DOMPurify from 'dompurify'
import MarkdownIt from 'markdown-it'
import { useMemo } from 'react'
import type { MouseEvent } from 'react'

import { STRINGS } from '../../strings'

const markdown = new MarkdownIt({ html: false, linkify: false, maxNesting: 16 })
markdown.renderer.rules.image = (tokens, index, options, env, renderer) =>
  markdown.utils.escapeHtml(renderer.renderInlineAsText(tokens[index].children ?? [], options, env))

function rendered(source: string): string {
  const clean = DOMPurify.sanitize(markdown.render(source), {
    USE_PROFILES: { html: true },
    FORBID_TAGS: ['script', 'style', 'img', 'video', 'audio', 'iframe', 'object', 'embed', 'form', 'input'],
    FORBID_ATTR: ['srcset'],
  })
  return clean.replaceAll('<pre><code', STRINGS.chat.markdown.copyButtonHtml)
}

export function Markdown({ source }: { source: string }) {
  const html = useMemo(() => rendered(source), [source])
  const copy = (event: MouseEvent<HTMLDivElement>) => {
    const target = event.target
    if (!(target instanceof HTMLButtonElement) || !target.classList.contains('copy-code')) return
    const code = target.parentElement?.querySelector('code')?.textContent ?? ''
    void navigator.clipboard?.writeText(code)
    target.textContent = STRINGS.chat.markdown.copied
    window.setTimeout(() => {
      if (target.isConnected) target.textContent = STRINGS.chat.markdown.copy
    }, 1200)
  }
  return <div className="markdown-body" onClick={copy} dangerouslySetInnerHTML={{ __html: html }} />
}
