import type { ReactNode } from 'react'

import { joinParts } from '../../strings'
import { folderName } from '../navigation/folderNames'

export function FolderPlace({
  folder,
  computer,
  mark,
}: {
  folder: string
  computer?: string
  mark?: ReactNode
}) {
  return (
    <span className="flex min-w-0 items-center gap-1.5 text-meta text-text-tertiary">
      {mark}
      <span className="truncate" title={folder}>
        {joinParts([computer, folderName(folder)])}
      </span>
    </span>
  )
}
