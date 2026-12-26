import { GhostIcon } from 'lucide-react'
import { Suspense, useState } from 'react'

import { ConversationFrame } from '../../features/conversation/ConversationFrame'
import { COMPOSER_AREA_ID, Composer } from '../../features/conversation/composer/Composer'
import { Greeting } from '../../features/home/Greeting'
import { Suggestions } from '../../features/home/Suggestions'
import { loadAhead } from '../../features/navigation/loadAhead'
import { goTo } from '../../features/navigation/useRoute'
import { Button } from '../../interface/actions/Button'
import { STRINGS } from '../../strings'
import type { Conversation, Project } from '../types'
import { ProjectMenu } from './ProjectMenu'
import { useNewChatComposer } from './useNewChatComposer'

const FirstTurn = loadAhead(async () => (await import('./FirstTurn')).default)

export function NewChat({
  identity,
  projects,
  onCreated,
}: {
  identity: string
  projects: readonly Project[]
  onCreated: (chat: Conversation, shown: boolean) => void
}) {
  const [projectId, setProjectId] = useState<string | null>(null)
  const project = projects.find(({ id }) => id === projectId) ?? null
  const { chat, modelMenu } = useNewChatComposer({
    identity,
    draftName: 'new',
    project,
    onCreated,
  })
  const { draft, setDraft, sentText, notice, firstPreview, send } = chat
  const waiting = sentText !== null
  return (
    <ConversationFrame
      label={STRINGS.frame.newChat}
      title={STRINGS.frame.newChat}
      actions={
        <Button
          variant="ghost"
          size="small"
          icon={GhostIcon}
          disabled={waiting}
          onClick={() => goTo({ page: 'newTemporary' })}
        >
          {STRINGS.home.temporary}
        </Button>
      }
      intro={waiting ? undefined : <Greeting title={STRINGS.home.greeting} />}
      below={
        draft === '' && (
          <Suggestions
            suggestions={STRINGS.home.hostedSuggestions}
            onChoose={({ text }) => {
              setDraft(text)
              document.getElementById(COMPOSER_AREA_ID)?.focus()
            }}
          />
        )
      }
      footer={
        <Composer
          draft={draft.trim() === sentText ? '' : draft}
          setDraft={setDraft}
          onSend={send}
          sending={waiting}
          focusOnOpen
          placeholder={STRINGS.home.placeholder}
          problem={notice === '' ? undefined : notice}
          tools={<ProjectMenu projects={projects} projectId={projectId} onChange={setProjectId} />}
          control={modelMenu}
        />
      }
    >
      <Suspense>
        {sentText !== null && <FirstTurn text={sentText} preview={firstPreview} />}
      </Suspense>
    </ConversationFrame>
  )
}
