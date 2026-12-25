export type CopiedText = string | (() => string)

export async function copyText(text: CopiedText): Promise<boolean> {
  const value = typeof text === 'function' ? text() : text
  try {
    await navigator.clipboard.writeText(value)
    return true
  } catch {
    return false
  }
}
