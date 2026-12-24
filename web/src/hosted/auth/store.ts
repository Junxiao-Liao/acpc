import { create } from 'zustand'

import type { Conversation, Identity } from '../types'
import { purgeDrafts } from '../../features/conversation/useDraft'

type HostedState = {
  identity: Identity | null
  active: Conversation | null
  setIdentity: (identity: Identity | null) => void
  select: (active: Conversation | null) => void
}

export const useHosted = create<HostedState>()((set, get) => ({
  identity: null,
  active: null,
  setIdentity: (identity) => {
    const previous = get().identity
    if (previous !== null && previous.email !== identity?.email) purgeDrafts(`${previous.email}\n`)
    set({ identity, active: null })
  },
  select: (active) => set({ active }),
}))
