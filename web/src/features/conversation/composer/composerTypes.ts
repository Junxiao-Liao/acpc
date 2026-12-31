import type { ReactNode } from 'react'

import type { SessionCommand } from '../../../hosted/types'
import type { SwarmChoice } from '../boards/useTaskChoices'
import type { ResearchChoice } from '../research/useResearchChoice'
import type { StopTurn } from '../useStopTurn'
import type { AddedThing } from './AddMenu'
import type { ChosenThing } from './pills/ChosenPill'

export type ComposerFileMatch = { path: string; deprioritized?: boolean }
export type SearchFiles = (
  query: string,
) => Promise<{ files: readonly ComposerFileMatch[]; scanning?: boolean; truncated?: boolean }>

export type ComposerBuiltinCommand = 'connect' | 'tiers' | 'bridge' | 'deep-research' | 'swarm'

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
  placeholder?: string
  tools?: ReactNode
  control?: ReactNode
  added?: readonly AddedThing[]
  chosen?: readonly ChosenThing[]
  research?: ResearchChoice
  swarm?: SwarmChoice
  problem?: string
  tone?: 'usual' | 'temporary'
  resting?: boolean
  focusOnOpen?: boolean
  turn?: StopTurn
  commands?: ComposerCommands
  searchFiles?: SearchFiles
}
