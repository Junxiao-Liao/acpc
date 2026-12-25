import { Check, Copy } from 'lucide-react'
import { useEffect, useState } from 'react'

import { STRINGS } from '../../strings'
import { Button } from './Button'
import { type CopiedText, copyText } from './copyText'
import { IconButton } from './IconButton'

const CONFIRMATION_MS = 1500

export function CopyButton({
  text,
  label = STRINGS.common.actions.copy,
  withText = false,
  size = 'small',
}: {
  text: CopiedText
  label?: string
  withText?: boolean
  size?: 'small' | 'medium'
}) {
  const [copied, setCopied] = useState(false)
  useEffect(() => {
    if (!copied) return
    const timer = window.setTimeout(() => setCopied(false), CONFIRMATION_MS)
    return () => window.clearTimeout(timer)
  }, [copied])
  const copy = () => void copyText(text).then(setCopied)
  const shown = copied ? STRINGS.common.actions.copied : label
  const icon = copied ? Check : Copy
  return withText ? (
    <Button size="small" variant="ghost" icon={icon} onClick={copy}>
      {shown}
    </Button>
  ) : (
    <IconButton size={size} icon={icon} label={shown} onClick={copy} />
  )
}
