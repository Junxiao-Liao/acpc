import { useCallback, useEffect, useState } from 'react'

import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import { fetchChatTargets, HostedError, setCloudEffort } from '../catalog/api'
import type { TargetsResponse } from '../types'

const TEXT = STRINGS.errors.hosted

export function useChatTargets(chatId: string | undefined) {
  const [targets, setTargets] = useState<TargetsResponse | null>(null)
  const [problem, setProblem] = useState<string | undefined>(undefined)

  const load = useCallback(
    async (signal?: AbortSignal) => {
      if (chatId === undefined) return
      try {
        const value = await fetchChatTargets(chatId, signal)
        if (signal?.aborted) return
        setTargets(value)
        setProblem(undefined)
      } catch (error) {
        if (signal?.aborted) return
        const unknown = error instanceof HostedError && error.status === 404
        setProblem(unknown ? TEXT.hostedTargetsUnavailable : TEXT.hostedTargetsLoadFailed)
      }
    },
    [chatId],
  )

  useEffect(() => {
    let controller = new AbortController()
    const loadAgain = () => {
      controller.abort()
      controller = new AbortController()
      void load(controller.signal)
    }
    loadAgain()
    const stopListening = useHosted.subscribe((now, before) => {
      if (now.catalogChanges !== before.catalogChanges) loadAgain()
    })
    return () => {
      stopListening()
      controller.abort()
    }
  }, [load])

  const changeEffort = async (thoughtLevel: string) => {
    if (targets === null || chatId === undefined) return
    try {
      await setCloudEffort(chatId, thoughtLevel)
      setTargets({ ...targets, effort: thoughtLevel })
    } catch {
      setProblem(TEXT.changeEffortNow)
    }
  }
  return { targets, problem, load, changeEffort }
}

export type ChatTargets = ReturnType<typeof useChatTargets>
