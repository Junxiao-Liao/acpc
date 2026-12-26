export type CopiedText = string | (() => string) | { png: () => Promise<Blob> }

export async function copyText(text: CopiedText): Promise<boolean> {
  try {
    if (typeof text === 'object')
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': text.png() })])
    else await navigator.clipboard.writeText(typeof text === 'function' ? text() : text)
    return true
  } catch {
    return false
  }
}
