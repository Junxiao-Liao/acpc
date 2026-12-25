import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import type { RegistryResolution } from '../api'
import { formatCommandLine } from './harnessDraft'

const TEXT = STRINGS.harnesses

export type PackageRunner = Extract<RegistryResolution, { kind: 'package_runner' }>

export function PackageConsent({
  runner,
  working,
  onAdd,
  onBack,
}: {
  runner: PackageRunner
  working: boolean
  onAdd: () => void
  onBack: () => void
}) {
  return (
    <div className="pb-2">
      <p className="text-text-secondary">{TEXT.registry.runs(runner.runner)}</p>
      <p className="mt-2.5 rounded-control bg-surface-hover px-3 py-2.5 font-mono text-meta wrap-anywhere">
        {formatCommandLine(runner.command, runner.args)}
      </p>
      {!runner.runner_available && (
        <p role="status" className="mt-2.5 text-warning">
          {TEXT.registry.runnerMissing(runner.runner)}
        </p>
      )}
      <div className="mt-5 flex justify-end gap-2">
        <Button onClick={onBack}>{STRINGS.common.actions.back}</Button>
        <Button variant="primary" working={working} onClick={onAdd}>
          {STRINGS.common.actions.add}
        </Button>
      </div>
    </div>
  )
}
