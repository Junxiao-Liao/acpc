import { Download, Ellipsis, ListFilter } from 'lucide-react'

import { HarnessTile } from '../../features/models/HarnessTile'
import { Button } from '../../interface/actions/Button'
import { IconButton } from '../../interface/actions/IconButton'
import { classNames } from '../../interface/classNames'
import { LONG_TEXT } from '../../interface/feedback/longText'
import { Spinner } from '../../interface/feedback/Spinner'
import { Switch } from '../../interface/fields/Switch'
import { Menu, MenuItem } from '../../interface/overlays/Menu'
import { joinParts, STRINGS } from '../../strings'
import type { ServerHarness } from './api'

const TEXT = STRINGS.administration.models

export type HarnessActions = { turn: (on: boolean) => void; update: () => void }

export type SharedAccess = 'key' | 'subscription' | null

const SHARED = { key: TEXT.usesSharedKey, subscription: TEXT.usesSharedSignIn }

function modelsText({ models, rules, sign_ins }: ServerHarness, shared: SharedAccess): string {
  if (models.length === 0 && shared !== null) return SHARED[shared]
  if (models.length === 0) return sign_ins.length > 0 ? TEXT.needsKeyOrSignIn : TEXT.needsKey
  if (rules.length === 0) return TEXT.allModels(models.length)
  return TEXT.someModels(models.filter((model) => model.is_offered).length, models.length)
}

function StateLine({
  harness,
  managed,
  shared,
}: {
  harness: ServerHarness
  managed: boolean
  shared: SharedAccess
}) {
  if (harness.work !== null)
    return (
      <span role="status" className="flex items-center gap-1.5">
        <Spinner className="[&>svg]:size-3.5" />
        {TEXT.work[harness.work]}
      </span>
    )
  if (managed && !harness.is_on)
    return harness.fits ? TEXT.off : TEXT.needsMemory(harness.memory_mb)
  return joinParts([modelsText(harness, shared), managed && harness.version])
}

export function ServerHarnessRow({
  harness,
  shared = null,
  actions,
  onChoose,
}: {
  harness: ServerHarness
  shared?: SharedAccess
  actions?: HarnessActions
  onChoose: () => void
}) {
  const { name, models, version, newest_version: newest } = harness
  const updatable = version !== null && newest !== null && newest !== version
  const busy = harness.work !== null
  return (
    <div className="px-4 py-3">
      <div className="flex min-h-9 items-center gap-4">
        <HarnessTile name={name} />
        <div className="min-w-0 flex-1">
          <p className="truncate font-medium">{name}</p>
          <div className="text-meta text-text-tertiary">
            <StateLine harness={harness} managed={actions !== undefined} shared={shared} />
          </div>
        </div>
        {actions === undefined ? (
          models.length > 0 && (
            <Button
              size="small"
              className="-my-1"
              aria-label={TEXT.chooseOf(name)}
              onClick={onChoose}
            >
              {TEXT.choose}
            </Button>
          )
        ) : (
          <div className="flex shrink-0 items-center gap-2">
            {updatable && harness.is_on && (
              <Button
                size="small"
                className="max-sm:hidden"
                disabled={busy}
                onClick={actions.update}
              >
                {TEXT.update}
              </Button>
            )}
            <Switch hideLabel label={name} checked={harness.is_on} onChange={actions.turn} />
            <Menu
              align="end"
              trigger={
                <IconButton
                  icon={Ellipsis}
                  label={STRINGS.frame.rowActions(name)}
                  className="-mr-2"
                />
              }
            >
              <MenuItem icon={ListFilter} disabled={models.length === 0} onSelect={onChoose}>
                {TEXT.choose}
              </MenuItem>
              <MenuItem icon={Download} disabled={busy || !updatable} onSelect={actions.update}>
                {updatable ? TEXT.updateTo(newest) : TEXT.upToDate}
              </MenuItem>
            </Menu>
          </div>
        )}
      </div>
      {harness.failure !== null && !busy && (
        <p className={classNames(LONG_TEXT, 'mt-2 ml-13 text-meta text-danger')}>
          {harness.failure}
        </p>
      )}
    </div>
  )
}
