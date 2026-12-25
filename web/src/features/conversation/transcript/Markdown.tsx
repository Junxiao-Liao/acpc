import DOMPurify from 'dompurify'
import { useLayoutEffect, useRef } from 'react'

import { STRINGS } from '../../../strings'
import { createMarkdownIt } from './markdownConfig'

const markdown = createMarkdownIt({ allowLinks: true })

function renderFragment(source: string): DocumentFragment | null {
  return DOMPurify.sanitize(markdown.render(source), {
    USE_PROFILES: { html: true },
    FORBID_TAGS: [
      'script',
      'style',
      'img',
      'video',
      'audio',
      'iframe',
      'object',
      'embed',
      'form',
      'input',
    ],
    FORBID_ATTR: ['srcset'],
    RETURN_DOM_FRAGMENT: true,
  })
}

function copyCode(button: HTMLButtonElement) {
  const code = button.parentElement?.querySelector('code')?.textContent ?? ''
  void navigator.clipboard?.writeText(code)
  button.textContent = STRINGS.chat.markdown.copied
  window.setTimeout(() => {
    if (button.isConnected) button.textContent = STRINGS.chat.markdown.copy
  }, 1200)
}

function attachCopyButtons(root: HTMLDivElement) {
  for (const pre of root.querySelectorAll('pre')) {
    if (pre.querySelector(':scope > button.copy-code') !== null) continue
    const button = document.createElement('button')
    button.type = 'button'
    button.className = 'copy-code'
    button.textContent = STRINGS.chat.markdown.copy
    button.addEventListener('click', () => copyCode(button))
    pre.prepend(button)
  }
}

function letKeyboardScroll(root: HTMLDivElement) {
  for (const table of root.querySelectorAll('table')) table.tabIndex = 0
}

export function Markdown({ source }: { source: string }) {
  const rootRef = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const root = rootRef.current
    if (root === null) return
    const fragment = renderFragment(source)
    if (fragment === null) {
      root.replaceChildren()
      return
    }
    root.replaceChildren(fragment)
    attachCopyButtons(root)
    letKeyboardScroll(root)
  }, [source])
  return <div ref={rootRef} className="markdown-body" />
}
