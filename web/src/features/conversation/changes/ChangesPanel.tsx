import { ChevronRight } from 'lucide-react'
import { useState } from 'react'

import { classNames } from '../../../interface/classNames'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { PanelPage } from '../../frame/SidePanel'
import { useConversationContext } from '../ConversationContext'
import { CODE_BLOCK } from '../steps/blockStyles'
import { shortPath } from '../steps/callDetails'
import { DiffLines } from '../steps/DiffView'
import { LineCounts } from '../steps/LineCounts'
import type { ChangedFile, SessionChanges } from './sessionChanges'

const TEXT = STRINGS.chat.changes

const FILES_OPEN_AT_FIRST = 8

function ChangedFileView({ file, openAtFirst }: { file: ChangedFile; openAtFirst: boolean }) {
  const [open, setOpen] = useState(openAtFirst)
  const { folder } = useConversationContext()
  const path = shortPath(file.path, folder)
  return (
    <li className={CODE_BLOCK} data-quote-from={path}>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className="flex w-full items-center gap-2 bg-surface-hover/60 px-3 py-2 text-left text-note transition-colors hover:bg-surface-hover focus-visible:-outline-offset-2 touch:min-h-11"
      >
        <Icon
          icon={ChevronRight}
          className={classNames(
            'size-3.5 text-text-tertiary transition-[rotate]',
            open && 'rotate-90',
          )}
        />
        <span className="min-w-0 flex-1 font-mono wrap-anywhere">{path}</span>
        <LineCounts added={file.added} removed={file.removed} />
      </button>
      {open &&
        file.diffs.map((diff, index) => (
          <div key={`change-${String(index)}`} className="border-t border-border">
            <DiffLines diff={diff} label={STRINGS.steps.changesOf(path)} whole />
          </div>
        ))}
    </li>
  )
}

export function ChangesPanel({
  changes,
  complete,
  onClose,
}: {
  changes: SessionChanges
  complete: boolean
  onClose: () => void
}) {
  const { files, added, removed } = changes
  return (
    <PanelPage
      title={TEXT.title}
      detail={
        <span className="flex gap-2.5">
          {TEXT.files(files.length)}
          <LineCounts added={added} removed={removed} />
        </span>
      }
      onClose={onClose}
    >
      <ul className="flex flex-col gap-3 p-4">
        {files.map((file, index) => (
          <ChangedFileView key={file.path} file={file} openAtFirst={index < FILES_OPEN_AT_FIRST} />
        ))}
      </ul>
      {!complete && (
        <p className="px-4 pb-6 text-center text-meta text-text-tertiary">{TEXT.earlier}</p>
      )}
    </PanelPage>
  )
}
