export type Recent = {
  folders: readonly string[]
  servers: readonly string[]
  dataFolder: string | null
}

export type OpenProblem = { text: string; detail?: string }

export type LauncherApi = {
  recent: () => Promise<Recent | null>
  openFolder: (folder?: string) => Promise<OpenProblem | null>
  connect: (address: string) => Promise<string | null>
  forget: (item: string) => Promise<void>
  chooseDataFolder: () => Promise<void>
  shareData: () => Promise<void>
  watchShown: (onShown: () => void) => () => void
  watchServerQuestion: (onAsk: () => void) => () => void
}

declare global {
  interface Window {
    acpcLauncher?: LauncherApi
  }
}
