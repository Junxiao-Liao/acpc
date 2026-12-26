const OWN_COMPUTER: readonly string[] = ['localhost', '127.0.0.1', '[::1]']

export function remoteOrigin(value: unknown): string | null {
  if (typeof value !== 'string') return null
  const text = value.trim()
  const address = text.includes('://') ? text : `https://${text}`
  if (!URL.canParse(address)) return null
  const { protocol, hostname, origin } = new URL(address)
  const isSafe = protocol === 'https:' || (protocol === 'http:' && OWN_COMPUTER.includes(hostname))
  return isSafe ? origin : null
}
