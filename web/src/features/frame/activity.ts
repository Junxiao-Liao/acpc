import { create } from 'zustand'

type Activity = {
  working: ReadonlySet<string>
  unread: ReadonlySet<string>
  setWorking: (id: string, working: boolean) => void
  setUnread: (id: string, unread: boolean) => void
  clear: () => void
}

const changed = (current: ReadonlySet<string>, id: string, member: boolean) => {
  if (current.has(id) === member) return current
  const next = new Set(current)
  if (member) next.add(id)
  else next.delete(id)
  return next
}

export const useActivity = create<Activity>()((set) => ({
  working: new Set(),
  unread: new Set(),
  setWorking: (id, working) =>
    set((current) => ({ working: changed(current.working, id, working) })),
  setUnread: (id, unread) => set((current) => ({ unread: changed(current.unread, id, unread) })),
  clear: () => set({ working: new Set(), unread: new Set() }),
}))

export function entryState(
  activity: Pick<Activity, 'working' | 'unread'>,
  id: string,
  waiting: boolean,
): 'working' | 'waiting' | 'unread' | undefined {
  if (waiting) return 'waiting'
  if (activity.working.has(id)) return 'working'
  return activity.unread.has(id) ? 'unread' : undefined
}
