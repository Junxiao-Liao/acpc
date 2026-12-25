import { ArrowUp, Folder, MoreHorizontal, Plus, Trash2 } from 'lucide-react'

import { Button } from '../../../src/interface/actions/Button'
import { CopyButton } from '../../../src/interface/actions/CopyButton'
import { IconButton } from '../../../src/interface/actions/IconButton'
import { KeyboardHint } from '../../../src/interface/actions/KeyboardHint'
import { LinkButton } from '../../../src/interface/actions/LinkButton'
import { PillButton } from '../../../src/interface/actions/PillButton'
import { StatusDot } from '../../../src/interface/feedback/StatusDot'
import { ListRow } from '../../../src/interface/layout/ListRow'
import { Sample } from './Sample'

export function ActionSamples() {
  return (
    <>
      <Sample title="Buttons">
        <Button variant="primary">Allow once</Button>
        <Button>Always allow</Button>
        <Button variant="ghost">Cancel</Button>
        <Button variant="danger">Delete</Button>
        <Button icon={Plus}>New project</Button>
        <Button variant="primary" working>
          Saving
        </Button>
        <Button disabled>Disabled</Button>
        <Button size="small">Small</Button>
        <LinkButton href="#sessions">All sessions</LinkButton>
      </Sample>
      <Sample title="Icon buttons">
        <IconButton icon={MoreHorizontal} label="More" />
        <IconButton icon={ArrowUp} label="Send" variant="primary" round />
        <IconButton icon={Folder} label="Open folder" variant="secondary" />
        <IconButton icon={Trash2} label="Delete" variant="danger" />
        <IconButton icon={Plus} label="Add" size="small" />
        <CopyButton text="cargo test" />
        <CopyButton text="cargo test" withText />
        <KeyboardHint keys="Ctrl K" />
      </Sample>
      <Sample title="Pills">
        <PillButton icon={Folder} opens>
          import
        </PillButton>
        <PillButton opens>codex / gpt-5.5 · High</PillButton>
        <PillButton active>Research</PillButton>
        <PillButton disabled>Ask</PillButton>
      </Sample>
      <Sample title="Rows">
        <div className="w-full">
          <ListRow title="Repair the import" href="#one" current />
          <ListRow
            title="Find out why the nightly import drops rows whose station code changed"
            href="#two"
            trailing={<StatusDot state="waiting" label="Waiting for you" />}
          />
          <ListRow
            title="Release to the build server"
            detail="/home/reader/import"
            href="#three"
            leading={<StatusDot state="online" label="Online" />}
            actions={<IconButton icon={MoreHorizontal} label="Session actions" size="small" />}
          />
        </div>
      </Sample>
    </>
  )
}
