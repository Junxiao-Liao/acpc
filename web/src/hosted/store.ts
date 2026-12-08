import { create } from 'zustand'

import type { Conversation, Identity } from './types'

type HostedState = {
  identity: Identity | null
  active: Conversation | null
  setIdentity: (identity: Identity | null) => void
  select: (active: Conversation | null) => void
}

export const useHosted = create<HostedState>()((set) => ({
  identity: null,
  active: null,
  setIdentity: (identity) => set({ identity, active: null }),
  select: (active) => set({ active }),
}))
