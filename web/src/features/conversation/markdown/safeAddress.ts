const OPENED_PROTOCOLS = new Set(['http:', 'https:', 'mailto:'])

export function safeAddress(address: string): string | undefined {
  try {
    return OPENED_PROTOCOLS.has(new URL(address).protocol) ? address : undefined
  } catch {
    return undefined
  }
}
