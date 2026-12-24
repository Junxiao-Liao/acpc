import DOMPurify from 'dompurify'
import { STRINGS } from '../../strings'
import type { Artifact } from './artifacts'
import { renderMarkdown } from './markdownPreview'
import { renderMermaidSvg } from './mermaidPreview'
import { escapeHtml, renderCsvHtml, renderJsonHtml } from './structuredPreview'

const FORBIDDEN = [
  'script',
  'style',
  'form',
  'link',
  'meta',
  'base',
  'iframe',
  'object',
  'embed',
  'img',
  'image',
  'foreignobject',
  'annotation-xml',
]

const HTML_TAGS = [
  'h1',
  'h2',
  'h3',
  'h4',
  'p',
  'div',
  'span',
  'strong',
  'em',
  'b',
  'i',
  'u',
  's',
  'small',
  'sub',
  'sup',
  'br',
  'hr',
  'ul',
  'ol',
  'li',
  'dl',
  'dt',
  'dd',
  'pre',
  'code',
  'blockquote',
  'table',
  'thead',
  'tbody',
  'tfoot',
  'tr',
  'th',
  'td',
  'caption',
  'details',
  'summary',
  'a',
]

const HTML_ATTRS = ['open', 'colspan', 'rowspan', 'scope']

const SVG_TAGS = [
  'svg',
  'g',
  'title',
  'desc',
  'rect',
  'circle',
  'ellipse',
  'line',
  'polyline',
  'polygon',
  'path',
  'text',
  'tspan',
]

const SVG_ATTRS = [
  'xmlns',
  'viewBox',
  'width',
  'height',
  'x',
  'y',
  'x1',
  'y1',
  'x2',
  'y2',
  'cx',
  'cy',
  'r',
  'rx',
  'ry',
  'points',
  'd',
  'fill',
  'stroke',
  'stroke-width',
  'opacity',
  'transform',
  'font-size',
  'text-anchor',
]

function sanitize(source: string, svg: boolean): string {
  const input = document.createElement('template')
  input.innerHTML = source
  const fragment = DOMPurify.sanitize(input.content, {
    ALLOWED_TAGS: svg ? SVG_TAGS : HTML_TAGS,
    ALLOWED_ATTR: svg ? SVG_ATTRS : HTML_ATTRS,
    FORBID_TAGS: FORBIDDEN,
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
    RETURN_DOM_FRAGMENT: true,
  }) as DocumentFragment
  const template = document.createElement('template')
  template.content.append(fragment)
  if (!svg) return template.innerHTML
  const root = template.content.childElementCount === 1 ? template.content.firstElementChild : null
  if (
    root !== null &&
    root.localName === 'svg' &&
    root.namespaceURI === 'http://www.w3.org/2000/svg'
  ) {
    return template.innerHTML
  }
  return STRINGS.chat.artifacts.svgUnavailableHtml
}

export async function artifactDocument(artifact: Artifact): Promise<string> {
  let body: string
  try {
    if (artifact.kind === 'mermaid') {
      const svg = await renderMermaidSvg(artifact.body)
      body =
        svg !== null ? sanitize(svg, true) : `<pre><code>${escapeHtml(artifact.body)}</code></pre>`
    } else if (artifact.kind === 'csv') {
      body = sanitize(renderCsvHtml(artifact.body), false)
    } else if (artifact.kind === 'json') {
      body = sanitize(renderJsonHtml(artifact.body), false)
    } else {
      const source = artifact.kind === 'markdown' ? renderMarkdown(artifact.body) : artifact.body
      body = sanitize(source, artifact.kind === 'svg')
    }
  } catch {
    body = STRINGS.chat.artifacts.previewUnavailableHtml
  }
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; base-uri 'none'; form-action 'none'"><title>${STRINGS.chat.artifacts.previewTitle}</title></head><body>${body}</body></html>`
}
