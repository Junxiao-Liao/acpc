import { FolderOpen, Server } from 'lucide-react'
import { useEffect, useState } from 'react'

import { BrandMark } from '../features/frame/BrandMark'
import { ActionCard } from '../interface/actions/ActionCard'
import { ErrorNotice } from '../interface/feedback/ErrorNotice'
import { STRINGS } from '../strings'
import type { LauncherApi } from './api'
import { ConnectDialog } from './ConnectDialog'
import { DataMenu } from './DataMenu'
import { RecentList } from './RecentList'
import { CHOOSER, useLauncher } from './useLauncher'

const TEXT = STRINGS.launcher

export function Launcher({ api }: { api: LauncherApi }) {
  const launcher = useLauncher(api)
  const [connecting, setConnecting] = useState(false)
  useEffect(() => api.watchServerQuestion(() => setConnecting(true)), [api])
  const { recent, opening, problem } = launcher
  const busy = opening !== null
  return (
    <div className="flex h-dvh flex-col bg-canvas">
      <div className="window-bar h-13 shrink-0" />
      <main className="min-h-0 flex-1 overflow-y-auto px-6">
        <div className="mx-auto flex min-h-full max-w-md flex-col justify-center pt-2 pb-10">
          <div className="mb-7 flex flex-col items-center gap-5">
            <BrandMark size={44} />
            <h1 className="text-[1.625rem]/8 font-semibold tracking-tight">{TEXT.title}</h1>
          </div>
          <div className="grid grid-cols-2 gap-3">
            <ActionCard
              icon={FolderOpen}
              working={opening === CHOOSER}
              disabled={busy}
              onClick={() => void launcher.openFolder()}
            >
              {TEXT.openFolder}
            </ActionCard>
            <ActionCard icon={Server} disabled={busy} onClick={() => setConnecting(true)}>
              {TEXT.connect}
            </ActionCard>
          </div>
          {problem !== null && (
            <div className="mt-4">
              <ErrorNotice title={problem} />
            </div>
          )}
          {recent !== null && <RecentList recent={recent} launcher={launcher} />}
        </div>
      </main>
      <footer className="flex h-12 shrink-0 items-center justify-center">
        {recent !== null && <DataMenu folder={recent.dataFolder} launcher={launcher} />}
      </footer>
      {connecting && (
        <ConnectDialog
          onConnect={async (address) => {
            const refused = await launcher.connect(address)
            if (refused === null) setConnecting(false)
            return refused
          }}
          onClose={() => setConnecting(false)}
        />
      )}
    </div>
  )
}
