import { Bell, ChevronDown, LogOut, Moon, Settings, Trash2 } from 'lucide-react'
import { useState } from 'react'

import { Button } from '../../../src/interface/actions/Button'
import { TextField } from '../../../src/interface/fields/TextField'
import { ConfirmDialog } from '../../../src/interface/overlays/ConfirmDialog'
import { Dialog } from '../../../src/interface/overlays/Dialog'
import { Drawer } from '../../../src/interface/overlays/Drawer'
import {
  Menu,
  MenuChoices,
  MenuItem,
  MenuLabel,
  MenuSeparator,
  MenuToggle,
  Submenu,
} from '../../../src/interface/overlays/Menu'
import { Popover } from '../../../src/interface/overlays/Popover'
import { useToast } from '../../../src/interface/overlays/Toast'
import { Sample } from './Sample'

export function OverlaySamples() {
  const [dialog, setDialog] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [drawer, setDrawer] = useState(false)
  const [alerts, setAlerts] = useState(true)
  const [theme, setTheme] = useState('dark')
  const toast = useToast()
  return (
    <Sample title="Overlays">
      <Menu trigger={<Button icon={ChevronDown}>Open menu</Button>}>
        <MenuLabel>reader@example.test</MenuLabel>
        <MenuItem icon={Settings} onSelect={() => {}} detail="Ctrl ,">
          Settings
        </MenuItem>
        <MenuToggle icon={Bell} checked={alerts} onChange={setAlerts}>
          Notifications
        </MenuToggle>
        <Submenu icon={Moon} label="Appearance" detail="Dark">
          <MenuChoices
            value={theme}
            onChange={setTheme}
            choices={[
              { value: 'system', label: 'System' },
              { value: 'light', label: 'Light' },
              { value: 'dark', label: 'Dark' },
            ]}
          />
        </Submenu>
        <MenuSeparator />
        <MenuItem icon={LogOut} onSelect={() => {}}>
          Sign out
        </MenuItem>
        <MenuItem icon={Trash2} danger onSelect={() => {}}>
          Delete
        </MenuItem>
      </Menu>
      <Button onClick={() => setDialog(true)}>Open dialog</Button>
      <Button onClick={() => setConfirming(true)}>Delete chat</Button>
      <Button onClick={() => setDrawer(true)}>Open drawer</Button>
      <Popover trigger={<Button>Open popover</Button>} label="Usage">
        <p>48,200 of 256,000</p>
      </Popover>
      <Button onClick={() => toast('Saved')}>Show message</Button>
      <Dialog
        open={dialog}
        onClose={() => setDialog(false)}
        title="New project"
        footer={
          <>
            <Button onClick={() => setDialog(false)}>Cancel</Button>
            <Button variant="primary" onClick={() => setDialog(false)}>
              Create
            </Button>
          </>
        }
      >
        <TextField label="Name" />
      </Dialog>
      <ConfirmDialog
        open={confirming}
        danger
        title="Delete this chat?"
        text="This cannot be undone."
        confirm="Delete"
        onClose={() => setConfirming(false)}
        onConfirm={() => setConfirming(false)}
      />
      <Drawer open={drawer} onClose={() => setDrawer(false)} side="left" label="Navigation">
        <p className="p-4">Conversations</p>
      </Drawer>
    </Sample>
  )
}
