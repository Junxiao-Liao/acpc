import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { FieldFrame } from '../../interface/fields/FieldFrame'
import { Select } from '../../interface/fields/Select'
import { TextField } from '../../interface/fields/TextField'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { OwnProvider, TypedProvider } from './api'

const TEXT = STRINGS.administration.models
const FORMAT_NAMES: Readonly<Record<string, string>> = TEXT.formats

export function OwnProviderDialog({
  provider,
  formats,
  working,
  onSave,
  onClose,
}: {
  provider: OwnProvider | null
  formats: readonly string[]
  working: boolean
  onSave: (provider: TypedProvider) => Promise<boolean>
  onClose: () => void
}) {
  const form = useId()
  const [name, setName] = useState(provider?.name ?? '')
  const [address, setAddress] = useState(provider?.address ?? '')
  const [format, setFormat] = useState(provider?.format ?? formats[0] ?? '')
  const [key, setKey] = useState('')
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    const typed = { name: name.trim(), address: address.trim(), format, key: key.trim() || null }
    if (await onSave(typed)) onClose()
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={provider === null ? TEXT.ownProvider : provider.name}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={form} variant="primary" working={working}>
            {STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <form id={form} className="flex flex-col gap-4" onSubmit={(event) => void submit(event)}>
        <TextField
          label={TEXT.name}
          required
          maxLength={60}
          autoComplete="off"
          value={name}
          onChange={(event) => setName(event.currentTarget.value)}
        />
        <TextField
          label={TEXT.address}
          type="url"
          required
          autoComplete="off"
          spellCheck={false}
          placeholder="https://models.example.com/v1"
          value={address}
          onChange={(event) => setAddress(event.currentTarget.value)}
          className="font-mono"
        />
        <FieldFrame label={TEXT.format}>
          <Select
            label={TEXT.format}
            value={format}
            options={formats.map((value) => ({ value, label: FORMAT_NAMES[value] ?? value }))}
            onChange={setFormat}
          />
        </FieldFrame>
        <TextField
          label={TEXT.key}
          type="password"
          autoComplete="off"
          spellCheck={false}
          placeholder={provider?.has_key ? TEXT.keyStays : TEXT.keyIfNeeded}
          value={key}
          onChange={(event) => setKey(event.currentTarget.value)}
          className="font-mono"
        />
      </form>
    </Dialog>
  )
}
