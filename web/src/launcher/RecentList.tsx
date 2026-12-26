import { Folder, Server, X } from 'lucide-react'

import { folderName, shortFolders } from '../features/navigation/folderNames'
import { IconButton } from '../interface/actions/IconButton'
import { Spinner } from '../interface/feedback/Spinner'
import { Icon } from '../interface/Icon'
import { ListRow } from '../interface/layout/ListRow'
import { STRINGS } from '../strings'
import type { Recent } from './api'
import type { LauncherState } from './useLauncher'

const TEXT = STRINGS.launcher

export function RecentList({ recent, launcher }: { recent: Recent; launcher: LauncherState }) {
  const shortFolder = shortFolders(recent.folders)
  const placeOf = (folder: string) => {
    const place = shortFolder(folder)
    return place === folderName(folder) ? undefined : place
  }
  const items = [
    ...recent.folders.map((folder) => ({
      id: folder,
      name: folderName(folder),
      detail: placeOf(folder),
      icon: Folder,
      problem: launcher.problems[folder],
      open: () => void launcher.openFolder(folder),
    })),
    ...recent.servers.map((address) => ({
      id: address,
      name: new URL(address).host,
      detail: undefined,
      icon: Server,
      problem: launcher.problems[address],
      open: () => void launcher.openServer(address),
    })),
  ]
  if (items.length === 0) return null
  return (
    <section aria-label={TEXT.recent} className="mt-7">
      <h2 className="px-2.5 pb-1.5 text-note font-medium text-text-tertiary">{TEXT.recent}</h2>
      <ul>
        {items.map(({ id, name, detail, icon, problem, open }) => (
          <li key={id}>
            <ListRow
              title={name}
              detail={
                problem === undefined ? (
                  detail
                ) : (
                  <span role="alert" className="block text-danger whitespace-normal wrap-anywhere">
                    {problem.text}
                    {problem.detail !== undefined && (
                      <span className="block">{problem.detail}</span>
                    )}
                  </span>
                )
              }
              hint={id}
              leading={
                launcher.opening.includes(id) ? (
                  <Spinner />
                ) : (
                  <Icon icon={icon} size="medium" className="text-text-tertiary" />
                )
              }
              onSelect={open}
              className="min-h-12 px-2.5 py-1.5"
              actions={
                <IconButton
                  icon={X}
                  size="small"
                  label={TEXT.forget(name)}
                  className="opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100 touch:opacity-100"
                  onClick={() => launcher.forget(id)}
                />
              }
            />
          </li>
        ))}
      </ul>
    </section>
  )
}
