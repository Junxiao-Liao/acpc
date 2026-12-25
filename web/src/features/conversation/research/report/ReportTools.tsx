import { Copy, Download, Ellipsis, Library, Printer } from 'lucide-react'

import { CopyButton } from '../../../../interface/actions/CopyButton'
import { copyText } from '../../../../interface/actions/copyText'
import { IconButton } from '../../../../interface/actions/IconButton'
import { Menu, MenuItem } from '../../../../interface/overlays/Menu'
import { useToast } from '../../../../interface/overlays/Toast'
import { STRINGS } from '../../../../strings'
import { downloadReport } from './downloadReport'

const TEXT = STRINGS.research

export function ReportTools({
  title,
  text,
  asMenu,
  onSources,
}: {
  title: string
  text: string
  asMenu: boolean
  onSources?: () => void
}) {
  const toast = useToast()
  const download = () => downloadReport(title, text)
  const print = () => window.print()
  const copy = () =>
    void copyText(text).then((copied) => {
      if (copied) toast(STRINGS.common.actions.copied)
    })
  if (asMenu)
    return (
      <Menu
        align="end"
        trigger={<IconButton icon={Ellipsis} label={STRINGS.common.actions.more} />}
      >
        {onSources !== undefined && (
          <MenuItem icon={Library} onSelect={onSources}>
            {TEXT.sourcesTab}
          </MenuItem>
        )}
        <MenuItem icon={Copy} onSelect={copy}>
          {STRINGS.common.actions.copy}
        </MenuItem>
        <MenuItem icon={Download} onSelect={download}>
          {TEXT.download}
        </MenuItem>
        <MenuItem icon={Printer} onSelect={print}>
          {TEXT.print}
        </MenuItem>
      </Menu>
    )
  return (
    <>
      {onSources !== undefined && (
        <IconButton icon={Library} label={TEXT.sourcesTab} onClick={onSources} />
      )}
      <CopyButton size="medium" text={text} />
      <IconButton icon={Download} label={TEXT.download} onClick={download} />
      <IconButton icon={Printer} label={TEXT.print} onClick={print} />
    </>
  )
}
