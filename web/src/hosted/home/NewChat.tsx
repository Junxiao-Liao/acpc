import { GhostIcon, Pencil } from 'lucide-react'
import { lazy, Suspense, useState } from 'react'

import { ConversationFrame } from '../../features/conversation/ConversationFrame'
import { Composer } from '../../features/conversation/composer/Composer'
import { Greeting } from '../../features/home/Greeting'
import { Suggestions } from '../../features/home/Suggestions'
import { goTo } from '../../features/navigation/useRoute'
import { Button } from '../../interface/actions/Button'
import { MenuItem } from '../../interface/overlays/Menu'
import { STRINGS } from '../../strings'
import type { Conversation, Project } from '../types'
import { ProjectMenu } from './ProjectMenu'
import { RenameDialog } from './RenameDialog'
import { useNewChatComposer } from './useNewChatComposer'

const FirstTurn = lazy(() => import('./FirstTurn'))

export function NewChat({
  identity,
  projects,
  onCreated,
}: {
  identity: string
  projects: readonly Project[]
  onCreated: (chat: Conversation) => void
}) {
  const [projectId, setProjectId] = useState<string | null>(null)
  const [title, setTitle] = useState<string | null>(null)
  const [renaming, setRenaming] = useState(false)
  const project = projects.find(({ id }) => id === projectId) ?? null
  const { chat, modelMenu } = useNewChatComposer({
    identity,
    draftName: 'new',
    project,
    title,
    onCreated,
  })
  const { draft, setDraft, sentText, notice, firstPreview, send } = chat
  const waiting = sentText !== null
  return (
    <>
      <ConversationFrame
        label={STRINGS.frame.newChat}
        title={title ?? STRINGS.frame.newChat}
        menu={
          <MenuItem icon={Pencil} onSelect={() => setRenaming(true)}>
            {STRINGS.works.newChat.rename}
          </MenuItem>
        }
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
              onChoose={({ text }) => setDraft(text)}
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
            tools={
              <ProjectMenu projects={projects} projectId={projectId} onChange={setProjectId} />
            }
            control={modelMenu}
          />
        }
      >
        <Suspense>
          {sentText !== null && <FirstTurn text={sentText} preview={firstPreview} />}
        </Suspense>
      </ConversationFrame>
      {renaming && (
        <RenameDialog
          title={title ?? ''}
          onRename={(next) => setTitle(next === '' ? null : next)}
          onClose={() => setRenaming(false)}
        />
      )}
    </>
  )
}
