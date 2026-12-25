import { Check, Copy } from 'lucide-react'
import { useEffect, useState } from 'react'

import { STRINGS } from '../../strings'
import { Button } from './Button'
import { IconButton } from './IconButton'

const CONFIRMATION_MS = 1500

export function CopyButton({
  text,
  label = STRINGS.common.actions.copy,
  withText = false,
}: {
  text: string | (() => string)
  label?: string
  withText?: boolean
}) {
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const timer = window.setTimeout(() => setCopied(false), CONFIRMATION_MS)
    return () => window.clearTimeout(timer)
  }, [copied])
  const copy = () => {
    const value = typeof text === 'function' ? text() : text
    void navigator.clipboard?.writeText(value).then(
      () => setCopied(true),
      () => {},
    )
  }
  const shown = copied ? STRINGS.common.actions.copied : label
  const icon = copied ? Check : Copy
  return withText ? (
    <Button size="small" variant="ghost" icon={icon} onClick={copy}>
      {shown}
    </Button>
  ) : (
    <IconButton size="small" icon={icon} label={shown} onClick={copy} />
  )
}
