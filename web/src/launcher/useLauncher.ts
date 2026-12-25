import { useCallback, useEffect, useState } from 'react'

import { STRINGS } from '../strings'
import type { LauncherApi, Recent } from './api'

const NOTHING: Recent = { home: '~', folders: [], servers: [], dataFolder: null }

export const CHOOSER = 'chooser'

export function useLauncher(api: LauncherApi) {
  const [recent, setRecent] = useState<Recent | null>(null)
  const [opening, setOpening] = useState<string | null>(null)
  const [problem, setProblem] = useState<string | null>(null)

  const read = useCallback(async () => {
    try {
      setRecent((await api.recent()) ?? NOTHING)
    } catch {
      setRecent(NOTHING)
    }
  }, [api])

  useEffect(() => {
    void read()
    return api.watchShown(() => void read())
  }, [api, read])

  const attempt = async (name: string, work: () => Promise<string | null>) => {
    if (opening !== null) return STRINGS.launcher.failed
    setOpening(name)
    setProblem(null)
    try {
      return await work()
    } catch {
      return STRINGS.launcher.failed
    } finally {
      setOpening(null)
      await read()
    }
  }

  return {
    recent,
    opening,
    problem,
    openFolder: async (folder?: string) =>
      setProblem(await attempt(folder ?? CHOOSER, () => api.openFolder(folder))),
    openServer: async (address: string) =>
      setProblem(await attempt(address, () => api.connect(address))),
    connect: (address: string) => attempt(address, () => api.connect(address)),
    forget: (item: string) => void api.forget(item).then(read),
    chooseDataFolder: () => void api.chooseDataFolder().then(read),
    shareData: () => void api.shareData().then(read),
  }
}

export type LauncherState = ReturnType<typeof useLauncher>
