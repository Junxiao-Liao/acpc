import type { ReactNode } from 'react'

import type { SessionCommand } from '../../../hosted/types'
import type { StopTurn } from '../useStopTurn'
import type { AddedThing } from './AddMenu'
import type { ChosenThing } from './ChosenPill'

export type ComposerFileMatch = { path: string; deprioritized?: boolean }

export type ComposerBuiltinCommand = 'connect' | 'tiers' | 'bridge'

export type ComposerCommands = {
  session?: readonly SessionCommand[]
  harness?: string
  builtin?: readonly ComposerBuiltinCommand[]
  onBuiltin?: (command: ComposerBuiltinCommand) => void
}

export type ComposerProps = {
  draft: string
  setDraft: (value: string) => void
  onSend: (text?: string) => Promise<boolean>
  sending: boolean
  disabled?: boolean
  canSend?: boolean
  maxBytes?: number
  placeholder?: string
  tools?: ReactNode
  control?: ReactNode
  added?: readonly AddedThing[]
  chosen?: readonly ChosenThing[]
  problem?: string
  tone?: 'usual' | 'temporary'
  resting?: boolean
  focusOnOpen?: boolean
  turn?: StopTurn
  commands?: ComposerCommands
  searchFiles?: (query: string) => Promise<ComposerFileMatch[]>
}
