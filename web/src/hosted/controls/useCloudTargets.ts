import { useEffect, useState } from 'react'

import { STRINGS } from '../../strings'
import { fetchCloudTargets } from '../catalog/api'
import type { TargetsResponse } from '../types'

export function useCloudTargets() {
  const [targets, setTargets] = useState<TargetsResponse | null>(null)
  const [problem, setProblem] = useState<string | undefined>(undefined)
  useEffect(() => {
    const controller = new AbortController()
    void fetchCloudTargets(controller.signal).then(
      (value) => {
        if (!controller.signal.aborted) setTargets(value)
      },
      () => {
        if (!controller.signal.aborted) setProblem(STRINGS.errors.hosted.targetCatalogUnavailable)
      },
    )
    return () => controller.abort()
  }, [])
  return { targets, problem }
}
