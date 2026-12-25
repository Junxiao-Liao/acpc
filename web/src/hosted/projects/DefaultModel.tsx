import { useMemo } from 'react'

import { ModelMenu } from '../../features/models/ModelMenu'
import type { ModelGroup } from '../../features/models/modelChoices'
import { STRINGS } from '../../strings'
import { targetGroups } from '../controls/targetGroups'
import { useCloudTargets } from '../controls/useCloudTargets'

const NO_CHOICE: ModelGroup = {
  harness: '',
  items: [{ harness: '', id: '', name: STRINGS.home.defaultModel }],
}

export function DefaultModel({
  harness,
  model,
  disabled = false,
  onChange,
}: {
  harness: string
  model: string
  disabled?: boolean
  onChange: (harness: string, model: string) => void
}) {
  const { targets, problem } = useCloudTargets()
  const groups = useMemo(() => {
    const offered = targetGroups(targets)
    return offered === null ? null : [NO_CHOICE, ...offered]
  }, [targets])
  return (
    <ModelMenu
      field
      source={{ kind: 'known', groups: problem === undefined ? groups : [NO_CHOICE] }}
      current={{ harness, model }}
      problem={problem}
      disabled={disabled}
      onChoose={async (choice) => {
        onChange(choice.harness, choice.id)
        return true
      }}
    />
  )
}
