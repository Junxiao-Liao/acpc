const ANSWER_LIMIT_MS = 10_000

type TokenAnswer = 'valid' | 'refused' | 'unreachable'

type SignInAnswer =
  { token: string } | { tryAgainInSeconds: number } | Exclude<TokenAnswer, 'valid'>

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

export async function requestToken(
  origin: string,
  name: string,
  password: string,
): Promise<SignInAnswer> {
  try {
    const answer = await fetch(`${origin}/api/auth/sign-in`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', 'x-acpc-client': 'native' },
      body: JSON.stringify({ name, password }),
      redirect: 'manual',
      signal: AbortSignal.timeout(ANSWER_LIMIT_MS),
    })
    if (answer.status === 401 || answer.status === 403) return 'refused'
    if (answer.status === 429)
      return { tryAgainInSeconds: Number(answer.headers.get('retry-after')) || 60 }
    const { token } = (await answer.json()) as { token?: unknown }
    return answer.ok && typeof token === 'string' ? { token } : 'unreachable'
  } catch {
    return 'unreachable'
  }
}
