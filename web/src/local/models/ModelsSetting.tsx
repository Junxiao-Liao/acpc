import { useState } from 'react'

import { harnessName, modelName } from '../../features/models/agentNames'
import { HarnessTile } from '../../features/models/HarnessTile'
import { ModelMenu } from '../../features/models/ModelMenu'
import { SaveMark, type SaveState } from '../../features/settings/SaveMark'
import { SettingGroup } from '../../features/settings/SettingGroup'
import { SettingRow } from '../../features/settings/SettingRow'
import { SettingsActions } from '../../features/settings/SettingsActions'
import { Spinner } from '../../interface/feedback/Spinner'
import { useProblem } from '../../interface/overlays/useProblem'
import { STRINGS } from '../../strings'
import type { Harness } from '../api'
import { errorMessage, requireSuccess } from '../api'
import { launchOf, useHarnessStates } from '../harnesses/harnessChecks'
import { NeedsHarness } from '../harnesses/NeedsHarness'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { modelGroupOf } from './harnessModels'

const TEXT = STRINGS.models

export function ModelsSetting({ workspace }: { workspace: LocalWorkspaceState }) {
  const { api, refresh, report } = workspace
  const tell = useProblem(report)
  const harnesses = workspace.harnesses ?? []
  const stateOf = useHarnessStates(api, harnesses, refresh)
  const [saving, setSaving] = useState<SaveState>('untouched')

  const save = async (harness: Harness, model: string) => {
    if (api === undefined) return false
    setSaving('saving')
    tell(null)
    try {
      requireSuccess(
        await api.saveHarness(harness.id, {
          ...launchOf(harness),
          default_model: model === '' ? null : model,
        }),
      )
      await refresh()
      setSaving('saved')
      return true
    } catch (error) {
      tell(errorMessage(error, TEXT.notSaved(harnessName(harness.id))))
      setSaving('untouched')
      return false
    }
  }

  if (harnesses.length === 0) return <NeedsHarness />
  return (
    <>
      <SettingsActions>
        <SaveMark state={saving} />
      </SettingsActions>
      <SettingGroup>
        {harnesses.map((harness) => {
          const shownName = harnessName(harness.id)
          const { state } = stateOf(harness)
          const unknown = (harness.models?.length ?? 0) === 0
          const model = harness.default_model ?? ''
          const group = modelGroupOf(harness, TEXT.chosenByHarness)
          const name = group.items.find(({ id }) => id === model)?.name ?? modelName(model)
          return (
            <SettingRow
              key={harness.id}
              leading={<HarnessTile name={shownName} />}
              title={shownName}
              detail={unknown && state !== 'checking' ? TEXT.notLoaded : undefined}
            >
              {unknown && state === 'checking' && <Spinner label={STRINGS.frame.loading} />}
              <div className="w-56 max-md:w-full">
                <ModelMenu
                  field
                  label={TEXT.defaultModelOf(shownName)}
                  source={{ kind: 'known', groups: [{ ...group, harness: '' }] }}
                  current={{ model, givenName: name }}
                  typedHarness={harness.id}
                  onChoose={({ id }) => save(harness, id)}
                />
              </div>
            </SettingRow>
          )
        })}
      </SettingGroup>
    </>
  )
}
