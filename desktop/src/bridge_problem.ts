export type BridgeProblem = 'refused' | 'not_accepted' | 'unreachable'

const ANSWER_LIMIT_MS = 10_000

export async function bridgeProblem(origin: string, token: string): Promise<BridgeProblem> {
  try {
    const answer = await fetch(`${origin}/api/auth/session`, {
      headers: { Authorization: `Bearer ${token}` },
      redirect: 'manual',
      signal: AbortSignal.timeout(ANSWER_LIMIT_MS),
    })
    await answer.body?.cancel()
    if (answer.status === 401 || answer.status === 403) return 'refused'
    return answer.ok ? 'not_accepted' : 'unreachable'
  } catch {
    return 'unreachable'
  }
}
