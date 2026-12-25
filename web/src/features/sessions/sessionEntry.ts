import type { ConversationEntry } from '../frame/conversationEntry'
import { matchesEveryWord } from '../search/matchesEveryWord'

export type SessionEntry = ConversationEntry & {
  harness?: string
  place?: string
  runsOn?: 'computer' | 'server'
}

export type SessionState = 'waiting' | 'working' | 'idle' | 'offline'

const RANK: Record<SessionState, number> = { waiting: 0, working: 1, idle: 2, offline: 3 }

export function sessionState({ online, state }: SessionEntry): SessionState {
  if (online !== true) return 'offline'
  return state === 'waiting' || state === 'working' ? state : 'idle'
}

const searchedText = ({ title, detail, harness, place }: SessionEntry) =>
  [title, detail, harness, place].join(' ')

export const foundSessions = (entries: readonly SessionEntry[], query: string): SessionEntry[] =>
  entries
    .filter((entry) => matchesEveryWord(searchedText(entry), query))
    .sort((a, b) => RANK[sessionState(a)] - RANK[sessionState(b)] || b.changedAt - a.changedAt)
