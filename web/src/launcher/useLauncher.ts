import { useCallback, useEffect, useState } from 'react'

import { STRINGS } from '../strings'
import type { LauncherApi, OpenProblem, Recent } from './api'

const NOTHING: Recent = { folders: [], servers: [], dataFolder: null }

export const CHOOSER = 'chooser'

type Problems = Readonly<Record<string, OpenProblem>>

const without = (name: string, problems: Problems): Problems =>
  Object.fromEntries(Object.entries(problems).filter(([other]) => other !== name))

const withoutOne = (name: string, names: readonly string[]): string[] =>
  names.filter((_, index) => index !== names.indexOf(name))

const failed = (): OpenProblem => ({ text: STRINGS.launcher.failed })

export function useLauncher(api: LauncherApi) {
  const [recent, setRecent] = useState<Recent | null>(null)
  const [opening, setOpening] = useState<readonly string[]>([])
  const [problems, setProblems] = useState<Problems>({})

  const read = useCallback(async () => {
    try {
      setRecent((await api.recent()) ?? NOTHING)
    } catch {
      setRecent(NOTHING)
    }
  }, [api])

  useEffect(() => {
    void read()
    return api.watchShown(() => {
      setProblems({})
      void read()
    })
  }, [api, read])

  const attempt = async (name: string, work: () => Promise<OpenProblem | null>) => {
    setOpening((names) => [...names, name])
    setProblems((known) => without(name, known))
    const problem = await work().catch(failed)
    setOpening((names) => withoutOne(name, names))
    await read()
    if (problem !== null) setProblems((known) => ({ ...known, [name]: problem }))
  }

  return {
    recent,
    opening,
    problems,
    openFolder: (folder?: string) => attempt(folder ?? CHOOSER, () => api.openFolder(folder)),
    openServer: (address: string) =>
      attempt(address, async () => {
        const text = await api.connect(address)
        return text === null ? null : { text }
      }),
    connect: async (address: string): Promise<string | null> => {
      const problem = await api.connect(address).catch(() => STRINGS.launcher.failed)
      await read()
      return problem
    },
    forget: (item: string) => void api.forget(item).then(read),
    chooseDataFolder: () => void api.chooseDataFolder().then(read),
    shareData: () => void api.shareData().then(read),
  }
}

export type LauncherState = ReturnType<typeof useLauncher>
