import { ChevronDown, ChevronUp, Eye } from 'lucide-react'
import { createContext, useContext, useState } from 'react'
import { Button } from '../../../interface/actions/Button'
import { CopyButton } from '../../../interface/actions/CopyButton'
import { ScrollArea } from '../../../interface/layout/ScrollArea'
import { STRINGS } from '../../../strings'
import { artifactOf } from '../../artifacts/artifacts'
import { useConversationContext } from '../ConversationContext'
import { HighlightedCode } from './HighlightedCode'
import { languageName } from './languageNames'

const FOLDED_LINES = 24
const FOLD_FROM = 30

export const BlockGrowsContext = createContext(false)

function PreviewButton({ language, text }: { language: string; text: string }) {
  const { preview } = useConversationContext()
  const growing = useContext(BlockGrowsContext)
  const artifact = growing || preview === undefined ? null : artifactOf(language, text)
  if (artifact === null || preview === undefined) return null
  return (
    <Button
      size="small"
      variant="ghost"
      icon={Eye}
      aria-label={STRINGS.chat.artifacts.open(artifact.label)}
      onClick={() => preview(artifact)}
    >
      {STRINGS.chat.artifacts.preview}
    </Button>
  )
}

export function CodeBlock({ language, text }: { language: string; text: string }) {
  const [open, setOpen] = useState(false)
  const growing = useContext(BlockGrowsContext)
  const code = text.replace(/\n$/, '')
  const lines = code.split('\n')
  const long = lines.length > FOLD_FROM
  const shown = long && !open ? lines.slice(0, FOLDED_LINES).join('\n') : code
  const name = languageName(language)
  return (
    <figure className="code-block">
      <figcaption>
        <span className="min-w-0 flex-1 truncate">{name}</span>
        <PreviewButton language={language} text={code} />
        <CopyButton text={code} />
      </figcaption>
      <ScrollArea label={name}>
        <pre>
          <HighlightedCode language={language} text={shown} growing={growing} />
        </pre>
      </ScrollArea>
      {long && (
        <Button
          size="small"
          variant="ghost"
          icon={open ? ChevronUp : ChevronDown}
          aria-expanded={open}
          className="w-full rounded-none border-t border-border"
          onClick={() => setOpen(!open)}
        >
          {open ? STRINGS.steps.showLess : STRINGS.steps.showAll(lines.length)}
        </Button>
      )}
    </figure>
  )
}
