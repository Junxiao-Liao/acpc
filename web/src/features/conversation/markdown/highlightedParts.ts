export type CodePart = { text: string; className?: string }

const ENTITIES: Record<string, string> = {
  '&amp;': '&',
  '&lt;': '<',
  '&gt;': '>',
  '&quot;': '"',
  '&#x27;': "'",
}

const unescaped = (text: string): string =>
  text.replace(/&(?:amp|lt|gt|quot|#x27);/g, (entity) => ENTITIES[entity])

export function highlightedParts(html: string): CodePart[] {
  const parts: CodePart[] = []
  const open: string[] = []
  for (const piece of html.split(/(<span class="[^"]*">|<\/span>)/)) {
    const opened = /^<span class="([^"]*)">$/.exec(piece)
    if (opened !== null) open.push(opened[1])
    else if (piece === '</span>') open.pop()
    else if (piece !== '') parts.push({ text: unescaped(piece), className: open[open.length - 1] })
  }
  return parts
}
