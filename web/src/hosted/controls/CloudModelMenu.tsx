import { useMemo } from 'react'

import { ModelMenu } from '../../features/models/ModelMenu'
import { STRINGS } from '../../strings'
import { targetGroups } from './targetGroups'
import type { ChatTargets } from './useChatTargets'

export function CloudModelMenu({
  chatTargets: { targets, problem, load, changeEffort },
  idle,
  openSignal,
  onSwitch,
}: {
  chatTargets: ChatTargets
  idle: boolean
  openSignal?: number
  onSwitch: (harness: string, model: string) => Promise<boolean>
}) {
  const groups = useMemo(() => targetGroups(targets), [targets])
  return (
    <ModelMenu
      source={{ kind: 'known', groups: problem === undefined ? groups : [] }}
      current={{ harness: targets?.harness, model: targets?.model }}
      effort={{
        current: targets?.effort ?? targets?.current_effort ?? undefined,
        options: targets?.effort_options ?? [],
        onChange: changeEffort,
      }}
      confirmText={STRINGS.chat.modelSearch.switchKeepsTranscript}
      problem={problem ?? (idle ? undefined : STRINGS.chat.modelSearch.waitForTurn)}
      openSignal={openSignal}
      onOpen={() => void load()}
      onChoose={async ({ harness, id }) => {
        if (!idle) return false
        const switched = await onSwitch(harness, id)
        await load()
        return switched
      }}
    />
  )
}
