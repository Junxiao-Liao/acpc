const ANSWER_LIMIT_MS = 10_000

type TokenAnswer = 'valid' | 'refused' | 'unreachable'

const post = (address: string, body: unknown, headers: Record<string, string> = {}) =>
  fetch(address, {
    method: 'POST',
    headers: { 'content-type': 'application/json', ...headers },
    body: JSON.stringify(body),
    redirect: 'manual',
    signal: AbortSignal.timeout(ANSWER_LIMIT_MS),
  })

export async function checkToken(origin: string, token: string): Promise<TokenAnswer> {
  try {
    const answer = await fetch(`${origin}/api/auth/session`, {
      headers: { Authorization: `Bearer ${token}` },
      redirect: 'manual',
      signal: AbortSignal.timeout(ANSWER_LIMIT_MS),
    })
    await answer.body?.cancel()
    if (answer.status === 401 || answer.status === 403) return 'refused'
    return answer.ok ? 'valid' : 'unreachable'
  } catch {
    return 'unreachable'
  }
}

export async function requestCode(origin: string, email: string): Promise<boolean> {
  try {
    const answer = await post(`${origin}/api/auth/otp/request`, { email })
    await answer.body?.cancel()
    return answer.status === 202
  } catch {
    return false
  }
}

export async function exchangeCode(
  origin: string,
  email: string,
  code: string,
): Promise<{ token: string } | Exclude<TokenAnswer, 'valid'>> {
  try {
    const answer = await post(
      `${origin}/api/auth/otp/verify`,
      { email, code },
      { 'x-acpc-client': 'native' },
    )
    if (answer.status === 401 || answer.status === 403) return 'refused'
    const { token } = (await answer.json()) as { token?: unknown }
    return answer.ok && typeof token === 'string' ? { token } : 'unreachable'
  } catch {
    return 'unreachable'
  }
}
