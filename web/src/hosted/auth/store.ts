import { create } from 'zustand'
import { keepOnlyDraftsOf } from '../../features/conversation/useDraft'
import type { Conversation, Identity } from '../types'

type HostedState = {
  identity: Identity | null
  active: Conversation | null
  catalogChanges: number
  setIdentity: (identity: Identity | null) => void
  select: (active: Conversation | null) => void
  catalogChanged: () => void
}

export const useHosted = create<HostedState>()((set) => ({
  identity: null,
  active: null,
  catalogChanges: 0,
  setIdentity: (identity) => {
    if (identity !== null) keepOnlyDraftsOf(identity.email)
    set({ identity, active: null })
  },
  select: (active) => set({ active }),
  catalogChanged: () => set(({ catalogChanges }) => ({ catalogChanges: catalogChanges + 1 })),
}))
