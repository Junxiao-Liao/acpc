import DOMPurify from 'dompurify'
import { useEffect, useMemo, useRef } from 'react'
import type { MouseEvent } from 'react'

import { createMarkdownIt } from './markdownConfig'
import { STRINGS } from '../../strings'

const markdown = createMarkdownIt({ allowLinks: true })

function rendered(source: string): string {
  return DOMPurify.sanitize(markdown.render(source), {
    USE_PROFILES: { html: true },
    FORBID_TAGS: ['script', 'style', 'img', 'video', 'audio', 'iframe', 'object', 'embed', 'form', 'input'],
    FORBID_ATTR: ['srcset'],
  })
}

function attachCopyButtons(root: HTMLDivElement) {
  for (const pre of root.querySelectorAll('pre')) {
    if (pre.querySelector(':scope > button.copy-code') !== null) continue
    const button = document.createElement('button')
    button.type = 'button'
    button.className = 'copy-code'
    button.textContent = STRINGS.chat.markdown.copy
    pre.prepend(button)
  }
}

export function Markdown({ source }: { source: string }) {
  const html = useMemo(() => rendered(source), [source])
  const rootRef = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (rootRef.current !== null) attachCopyButtons(rootRef.current)
  }, [html])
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
  return <div ref={rootRef} className="markdown-body" onClick={copy} dangerouslySetInnerHTML={{ __html: html }} />
}
