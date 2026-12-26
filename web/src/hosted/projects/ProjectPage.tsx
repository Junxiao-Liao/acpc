import { Trash2 } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'

import { ARTIFACT_PARTS, ArtifactPane } from '../../features/artifacts/ArtifactPane'
import { fileArtifact } from '../../features/artifacts/artifacts'
import { Composer } from '../../features/conversation/composer/Composer'
import { purgeDraftsOf } from '../../features/conversation/useDraft'
import { type ConversationEntry, shownTime } from '../../features/frame/conversationEntry'
import { Page } from '../../features/frame/Page'
import { SidePanel } from '../../features/frame/SidePanel'
import { useLoadAhead } from '../../features/navigation/loadAhead'
import { routeAddress } from '../../features/navigation/routes'
import { goTo } from '../../features/navigation/useRoute'
import { Button } from '../../interface/actions/Button'
import { ListRow } from '../../interface/layout/ListRow'
import { ConfirmDialog } from '../../interface/overlays/ConfirmDialog'
import { MenuItem } from '../../interface/overlays/Menu'
import { useToast } from '../../interface/overlays/Toast'
import { STRINGS } from '../../strings'
import { deleteProject } from '../catalog/api'
import FirstTurn from '../home/FirstTurn'
import { useNewChatComposer } from '../home/useNewChatComposer'
import type { Conversation, Project, ProjectFile } from '../types'
import { ProjectSettings } from './ProjectSettings'

function ProjectChats({
  entries,
  more,
}: {
  entries: readonly ConversationEntry[]
  more?: () => void
}) {
  return (
    <section aria-label={STRINGS.projects.chats} className="mt-8">
      <h2 className="mb-1 px-2.5 font-medium">{STRINGS.projects.chats}</h2>
      {entries.length === 0 && (
        <p className="px-2.5 py-2 text-text-tertiary">{STRINGS.projects.noChats}</p>
      )}
      {entries.map((entry) => (
        <ListRow
          key={entry.id}
          title={entry.title}
          href={routeAddress(entry.route)}
          trailing={
            <span className="shrink-0 text-meta text-text-tertiary">
              {shownTime(entry.changedAt, Date.now())}
            </span>
          }
        />
      ))}
      {more !== undefined && (
        <Button variant="ghost" size="small" className="mt-2" onClick={more}>
          {STRINGS.frame.older}
        </Button>
      )}
    </section>
  )
}

const newChatDraft = ({ id }: Project): string => `new-${id}`

function DeleteProjectDialog({
  project,
  chatIds,
  onDeleted,
  onClose,
}: {
  project: Project
  chatIds: readonly string[]
  onDeleted: () => void
  onClose: () => void
}) {
  const toast = useToast()
  const [working, setWorking] = useState(false)
  const remove = async () => {
    setWorking(true)
    try {
      await deleteProject(project.id)
      purgeDraftsOf([newChatDraft(project), ...chatIds])
      onDeleted()
    } catch {
      toast(STRINGS.projects.removeFailed, 'error')
      onClose()
    }
  }
  return (
    <ConfirmDialog
      open
      danger
      title={STRINGS.projects.removeTitle(project.title)}
      text={STRINGS.projects.removeText}
      confirm={STRINGS.projects.removeProject}
      working={working}
      onClose={onClose}
      onConfirm={() => void remove()}
    />
  )
}

export default function ProjectPage({
  identity,
  project,
  entries,
  more,
  loadChats,
  onChanged,
  onDeleted,
  onCreated,
}: {
  identity: string
  project: Project
  entries: readonly ConversationEntry[]
  more?: () => void
  loadChats: (projectId: string, reset: boolean) => Promise<void>
  onChanged: () => void
  onDeleted: () => void
  onCreated: (chat: Conversation, shown: boolean) => void
}) {
  const [deleting, setDeleting] = useState(false)
  const [shownFile, setShownFile] = useState<ProjectFile | null>(null)
  const shownArtifact = useMemo(
    () => shownFile && fileArtifact(shownFile.name, shownFile.content),
    [shownFile],
  )
  const { chat, modelMenu } = useNewChatComposer({
    identity,
    draftName: newChatDraft(project),
    project,
    onCreated,
  })
  useLoadAhead(ARTIFACT_PARTS)
  useEffect(() => {
    void loadChats(project.id, true)
  }, [loadChats, project.id])
  return (
    <>
      <Page
        title={project.title}
        back={{ label: STRINGS.frame.projects, address: routeAddress({ page: 'projects' }) }}
        menu={
          <MenuItem icon={Trash2} danger onSelect={() => setDeleting(true)}>
            {STRINGS.projects.removeProject}
          </MenuItem>
        }
      >
        <div className="grid grid-cols-[minmax(0,1fr)] gap-x-10 gap-y-10 @3xl:grid-cols-[minmax(0,1fr)_19rem]">
          <div className="min-w-0">
            {chat.sentText !== null && (
              <div className="mb-6">
                <FirstTurn text={chat.sentText} preview={chat.firstPreview} />
              </div>
            )}
            <Composer
              draft={chat.draft.trim() === chat.sentText ? '' : chat.draft}
              setDraft={chat.setDraft}
              onSend={chat.send}
              sending={chat.sentText !== null}
              placeholder={STRINGS.projects.newChatIn(project.title)}
              problem={chat.notice === '' ? undefined : chat.notice}
              control={modelMenu}
            />
            <ProjectChats entries={entries} more={more} />
          </div>
          <ProjectSettings
            key={project.id}
            project={project}
            onChanged={onChanged}
            onOpenFile={setShownFile}
          />
        </div>
      </Page>
      {shownArtifact !== null && (
        <SidePanel label={shownArtifact.label} onClose={() => setShownFile(null)}>
          <ArtifactPane artifact={shownArtifact} onClose={() => setShownFile(null)} />
        </SidePanel>
      )}
      {deleting && (
        <DeleteProjectDialog
          project={project}
          chatIds={entries.map(({ id }) => id)}
          onClose={() => setDeleting(false)}
          onDeleted={() => {
            onDeleted()
            goTo({ page: 'projects' }, { replace: true })
          }}
        />
      )}
    </>
  )
}
