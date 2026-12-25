import { readFileSync } from 'node:fs'

export function hostedPageHeaders(): Record<string, string> {
  const lines = readFileSync(new URL('./public/_headers', import.meta.url), 'utf8').split('\n')
  return Object.fromEntries(
    lines
      .map((line) => /^\s+([A-Za-z-]+):\s*(.+)$/.exec(line))
      .filter((match) => match !== null)
      .map((match) => [match[1], match[2]]),
  )
}

export function keepFontsAsFiles(file: string): boolean | undefined {
  return file.endsWith('.woff2') ? false : undefined
}
