import { useCallback, useEffect, useMemo, useState } from 'react'

import { ModelMenu } from '../../features/models/ModelMenu'
import { STRINGS } from '../../strings'
import { fetchChatTargets, HostedError, setCloudEffort } from '../catalog/api'
import type { TargetsResponse } from '../types'
import { targetGroups } from './targetGroups'

export function CloudModelMenu({
  chatId,
  idle,
  refreshKey,
  openSignal,
  onSwitch,
}: {
  chatId: string
  idle: boolean
  refreshKey: unknown
  openSignal?: number
  onSwitch: (harness: string, model: string) => Promise<boolean>
}) {
  const [targets, setTargets] = useState<TargetsResponse | null>(null)
  const [problem, setProblem] = useState<string | undefined>(undefined)

  const load = useCallback(
    (signal?: AbortSignal) =>
      fetchChatTargets(chatId, signal).then(
        (value) => {
          if (signal?.aborted) return
          setTargets(value)
          setProblem(undefined)
        },
        (error: unknown) => {
          if (signal?.aborted) return
          setProblem(
            error instanceof HostedError && error.status === 404
              ? STRINGS.errors.hosted.hostedTargetsUnavailable
              : STRINGS.errors.hosted.hostedTargetsLoadFailed,
          )
        },
      ),
    [chatId],
  )

  useEffect(() => {
    if (refreshKey === true) return
    const controller = new AbortController()
    void load(controller.signal)
    return () => controller.abort()
  }, [load, refreshKey])

  const groups = useMemo(() => targetGroups(targets), [targets])
  const changeEffort = async (thoughtLevel: string) => {
    if (targets === null) return
    try {
      await setCloudEffort(chatId, thoughtLevel)
      setTargets({ ...targets, effort: thoughtLevel })
    } catch {
      setProblem(STRINGS.errors.hosted.changeEffortNow)
    }
  }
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
