import DOMPurify from 'dompurify'

import { STRINGS } from '../../strings'
import artifactPageStyles from './artifactPage.css?url'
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

const DIAGRAM_TAGS = [...SVG_TAGS, 'defs', 'marker']

const DIAGRAM_ATTRS = [
  ...SVG_ATTRS,
  'id',
  'class',
  'dx',
  'dy',
  'refX',
  'refY',
  'markerUnits',
  'markerWidth',
  'markerHeight',
  'orient',
  'marker-start',
  'marker-end',
  'dominant-baseline',
]

type Content = 'html' | 'svg' | 'diagram'

const ALLOWED: Record<Content, { tags: string[]; attributes: string[] }> = {
  html: { tags: HTML_TAGS, attributes: HTML_ATTRS },
  svg: { tags: SVG_TAGS, attributes: SVG_ATTRS },
  diagram: { tags: DIAGRAM_TAGS, attributes: DIAGRAM_ATTRS },
}

function atItsOwnSize(diagram: Element): void {
  const [, , width, height] = (diagram.getAttribute('viewBox') ?? '').split(/[\s,]+/)
  if (width === undefined || height === undefined) return
  diagram.setAttribute('width', width)
  diagram.setAttribute('height', height)
}

function sanitize(source: string, content: Content): string {
  const input = document.createElement('template')
  input.innerHTML = source
  const fragment = DOMPurify.sanitize(input.content, {
    ALLOWED_TAGS: ALLOWED[content].tags,
    ALLOWED_ATTR: ALLOWED[content].attributes,
    FORBID_TAGS: FORBIDDEN,
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
    RETURN_DOM_FRAGMENT: true,
  }) as DocumentFragment
  const template = document.createElement('template')
  template.content.append(fragment)
  if (content === 'html') return template.innerHTML
  const root = template.content.childElementCount === 1 ? template.content.firstElementChild : null
  if (
    root !== null &&
    root.localName === 'svg' &&
    root.namespaceURI === 'http://www.w3.org/2000/svg'
  ) {
    if (content === 'diagram') atItsOwnSize(root)
    return template.innerHTML
  }
  return STRINGS.chat.artifacts.unavailableHtml
}

async function artifactBody({ kind, body }: Artifact): Promise<string> {
  switch (kind) {
    case 'mermaid': {
      const svg = await renderMermaidSvg(body)
      return svg === null
        ? `<pre><code>${escapeHtml(body)}</code></pre>`
        : `<div class="diagram">${sanitize(svg, 'diagram')}</div>`
    }
    case 'csv':
      return sanitize(renderCsvHtml(body), 'html')
    case 'json':
      return sanitize(renderJsonHtml(body), 'html')
    case 'markdown':
      return sanitize(renderMarkdown(body), 'html')
    case 'text':
      return `<pre><code>${escapeHtml(body)}</code></pre>`
    default:
      return sanitize(body, kind)
  }
}

export async function artifactDocument(artifact: Artifact): Promise<string> {
  const styles = new URL(artifactPageStyles, document.baseURI).href
  const theme = document.documentElement.dataset.theme ?? 'auto'
  const body = await artifactBody(artifact).catch(() => STRINGS.chat.artifacts.unavailableHtml)
  return `<!doctype html><html lang="en" data-kind="${artifact.kind}" data-theme="${theme}"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src ${styles}; font-src data:; base-uri 'none'; form-action 'none'"><title>${escapeHtml(artifact.label)}</title><link rel="stylesheet" href="${styles}"></head><body>${body}</body></html>`
}
