import { Monitor, Moon, Sun } from 'lucide-react'
import { useState } from 'react'

import { Checkbox } from '../../../src/interface/fields/Checkbox'
import { Combobox } from '../../../src/interface/fields/Combobox'
import { SegmentedControl } from '../../../src/interface/fields/SegmentedControl'
import { Select } from '../../../src/interface/fields/Select'
import { Switch } from '../../../src/interface/fields/Switch'
import { TextArea } from '../../../src/interface/fields/TextArea'
import { TextField } from '../../../src/interface/fields/TextField'
import { Sample } from './Sample'

const MODELS = [
  { value: 'gpt-5.5', label: 'GPT-5.5', description: 'Best for long coding work' },
  { value: 'gpt-5.5-mini', label: 'GPT-5.5 mini' },
  { value: 'claude-opus-5', label: 'Claude Opus 5' },
]

export function FieldSamples() {
  const [model, setModel] = useState('gpt-5.5')
  const [theme, setTheme] = useState('system')
  const [checked, setChecked] = useState(true)
  return (
    <>
      <Sample title="Fields">
        <TextField label="Server address" placeholder="https://acpc.example.com" />
        <TextField label="Access token" error="The host did not accept this token." />
        <TextArea label="Instructions" detail="Sent with every message of the project" />
      </Sample>
      <Sample title="Choices">
        <div className="w-60">
          <Select label="Model" value={model} options={MODELS} onChange={setModel} />
        </div>
        <Select
          label="Quiet model"
          value={model}
          options={MODELS}
          onChange={setModel}
          variant="quiet"
        />
        <Combobox
          label="Search a model"
          value={model}
          options={MODELS}
          onChange={setModel}
          searchText="Search models"
          emptyText="No match"
        />
        <SegmentedControl
          label="Appearance"
          value={theme}
          onChange={setTheme}
          options={[
            { value: 'system', label: 'System', icon: Monitor },
            { value: 'light', label: 'Light', icon: Sun },
            { value: 'dark', label: 'Dark', icon: Moon },
          ]}
        />
        <div className="w-full">
          <Switch label="Notifications" checked={checked} onChange={setChecked} />
          <Switch label="Off" checked={!checked} onChange={(next) => setChecked(!next)} />
          <Checkbox label="Remember this choice" checked={checked} onChange={setChecked} />
        </div>
      </Sample>
    </>
  )
}
