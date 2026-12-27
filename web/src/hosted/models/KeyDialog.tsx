import { ExternalLink } from 'lucide-react'
import { type FormEvent, useId, useState } from 'react'

import { Button } from '../../interface/actions/Button'
import { TextField } from '../../interface/fields/TextField'
import { Icon } from '../../interface/Icon'
import { Dialog } from '../../interface/overlays/Dialog'
import { STRINGS } from '../../strings'
import type { KeyProvider } from './api'

const TEXT = STRINGS.administration.models

export function KeyDialog({
  provider,
  working,
  onSave,
  onClose,
}: {
  provider: KeyProvider
  working: boolean
  onSave: (key: string) => Promise<boolean>
  onClose: () => void
}) {
  const form = useId()
  const [key, setKey] = useState('')
  const submit = async (event: FormEvent) => {
    event.preventDefault()
    if (await onSave(key.trim())) onClose()
  }
  return (
    <Dialog
      open
      onClose={onClose}
      title={TEXT.keyOf(provider.name)}
      description={TEXT.keySafety}
      footer={
        <>
          <Button onClick={onClose}>{STRINGS.common.actions.cancel}</Button>
          <Button type="submit" form={form} variant="primary" working={working}>
            {STRINGS.common.actions.save}
          </Button>
        </>
      }
    >
      <form id={form} onSubmit={(event) => void submit(event)}>
        <TextField
          label={TEXT.key}
          type="password"
          required
          autoComplete="off"
          spellCheck={false}
          value={key}
          onChange={(event) => setKey(event.currentTarget.value)}
          className="font-mono"
        />
        {provider.key_page !== null && (
          <a
            href={provider.key_page}
            target="_blank"
            rel="noopener noreferrer"
            className="mt-3 inline-flex items-center gap-1.5 text-meta font-medium text-accent hover:underline"
          >
            {TEXT.getKey(provider.name)}
            <Icon icon={ExternalLink} />
          </a>
        )}
      </form>
    </Dialog>
  )
}
