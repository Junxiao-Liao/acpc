import { LONGEST_SHOWN } from './artifacts'
import './diagram.css'

const MOST_LINES = 10_000

type Mermaid = typeof import('mermaid')['default']

let mermaidPromise: Promise<Mermaid> | null = null
let renderOrdinal = 0

function loadMermaid(): Promise<Mermaid> {
  mermaidPromise ??= import('mermaid').then((module) => {
    module.default.initialize({
      startOnLoad: false,
      securityLevel: 'strict',
      maxTextSize: LONGEST_SHOWN,
      maxEdges: MOST_LINES,
      htmlLabels: false,
      flowchart: { htmlLabels: false },
    })
    return module.default
  })
  return mermaidPromise
}

export async function renderMermaidSvg(source: string): Promise<string | null> {
  const place = document.createElement('div')
  place.className = 'diagram diagram-measure'
  document.body.append(place)
  try {
    const mermaid = await loadMermaid()
    renderOrdinal += 1
    const rendered = await mermaid.render(`acpc-mermaid-${renderOrdinal}`, source, place)
    return rendered.svg
  } catch {
    return null
  } finally {
    place.remove()
  }
}
