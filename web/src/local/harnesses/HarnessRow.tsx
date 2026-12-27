import { LogIn, MoreHorizontal, Pencil, RotateCw, Trash2 } from 'lucide-react'

import { harnessName } from '../../features/models/agentNames'
import { HarnessTile } from '../../features/models/HarnessTile'
import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { LONG_TEXT } from '../../interface/feedback/longText'
import { Menu, MenuItem, MenuSeparator } from '../../interface/overlays/Menu'
import { joinParts, STRINGS } from '../../strings'
import type { Harness } from '../api'
import { HarnessStateMark } from './HarnessStateMark'
import type { HarnessState } from './harnessChecks'
import { formatCommandLine } from './harnessDraft'

const TEXT = STRINGS.harnesses

type HarnessRowActions = {
  signIn: () => void
  check: () => void
  edit: () => void
  remove: () => void
}

type Step = { label: string; act: () => void }

function nextStep(harness: Harness, state: HarnessState, actions: HarnessRowActions): Step | null {
  switch (state.state) {
    case 'signIn':
      return harness.login === null
        ? { label: TEXT.setUp, act: actions.edit }
        : { label: TEXT.signIn, act: actions.signIn }
    case 'absent':
      return { label: TEXT.setUp, act: actions.edit }
    case 'failed':
      return { label: TEXT.check, act: actions.check }
    default:
      return null
  }
}

function StateLine({ harness, state }: { harness: Harness; state: HarnessState }) {
  const models = harness.models?.length ?? 0
  const facts = joinParts([
    models > 0 && TEXT.models(models),
    harness.consumer_subscription && TEXT.subscription,
  ])
  return (
    <div className="mt-0.5 flex min-w-0 flex-wrap items-center gap-x-3 text-meta text-text-tertiary">
      <HarnessStateMark state={state.state} />
      {facts !== '' && <span>{facts}</span>}
    </div>
  )
}

export function HarnessRow({
  harness,
  state,
  working,
  actions,
}: {
  harness: Harness
  state: HarnessState
  working: boolean
  actions: HarnessRowActions
}) {
  const name = harnessName(harness.id)
  const step = nextStep(harness, state, actions)
  return (
    <li className="flex min-h-16 flex-col justify-center gap-1.5 px-4 py-3">
      <div className="flex items-center gap-3">
        <HarnessTile name={name} />
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-baseline gap-2.5">
            <p className="max-w-full shrink-0 truncate font-medium">{name}</p>
            <span className="min-w-0 truncate font-mono text-note text-text-tertiary max-sm:hidden">
              {formatCommandLine(harness.command, harness.args)}
            </span>
          </div>
          <StateLine harness={harness} state={state} />
        </div>
        <div className="flex shrink-0 items-center gap-1.5">
          {step !== null && (
            <Button size="small" working={working} onClick={step.act}>
              {step.label}
            </Button>
          )}
          <Menu
            align="end"
            trigger={
              <IconButton
                icon={MoreHorizontal}
                size="small"
                label={STRINGS.frame.rowActions(name)}
              />
            }
          >
            {state.state !== 'absent' && (
              <MenuItem
                icon={RotateCw}
                disabled={state.state === 'checking'}
                onSelect={actions.check}
              >
                {TEXT.check}
              </MenuItem>
            )}
            {harness.login !== null && state.state !== 'absent' && (
              <MenuItem icon={LogIn} onSelect={actions.signIn}>
                {TEXT.signIn}
              </MenuItem>
            )}
            <MenuItem icon={Pencil} onSelect={actions.edit}>
              {STRINGS.common.actions.edit}
            </MenuItem>
            <MenuSeparator />
            <MenuItem icon={Trash2} danger onSelect={actions.remove}>
              {STRINGS.common.actions.remove}
            </MenuItem>
          </Menu>
        </div>
      </div>
      {state.state === 'failed' && (
        <p className={classNames(LONG_TEXT, 'ml-12 text-meta text-danger')}>{state.error}</p>
      )}
    </li>
  )
}
