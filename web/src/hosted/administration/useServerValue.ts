import { useCallback, useEffect, useState } from 'react'

import { useToast } from '../../interface/overlays/Toast'
import { useProblem } from '../../interface/overlays/useProblem'
import { failureWithReason } from '../catalog/api'

type ServerValue<T> = {
  value: T | null
  failed: boolean
  working: boolean
  load: () => void
  change: (action: () => Promise<T>, failure: string) => Promise<boolean>
}

export function useServerValue<T>(read: (signal?: AbortSignal) => Promise<T>): ServerValue<T> {
  const tell = useProblem(useToast())
  const [value, setValue] = useState<T | null>(null)
  const [failed, setFailed] = useState(false)
  const [working, setWorking] = useState(false)
  const load = useCallback(
    (signal?: AbortSignal) => {
      setFailed(false)
      read(signal).then(setValue, () => setFailed(signal?.aborted !== true))
    },
    [read],
  )
  useEffect(() => {
    const controller = new AbortController()
    load(controller.signal)
    return () => controller.abort()
  }, [load])
  const change = async (action: () => Promise<T>, failure: string) => {
    tell(null)
    setWorking(true)
    try {
      setValue(await action())
      return true
    } catch (error) {
      tell(failureWithReason(failure, error))
      return false
    } finally {
      setWorking(false)
    }
  }
  const loadAgain = useCallback(() => load(), [load])
  return { value, failed, working, load: loadAgain, change }
}
