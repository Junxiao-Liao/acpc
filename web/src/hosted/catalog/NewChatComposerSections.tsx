import type { Dispatch, SetStateAction } from 'react'
import { STRINGS } from '../../strings'
import type { AttemptPreview, Project } from '../types'

type NewChatMetadataFieldsProps = {
  title: string
  setTitle: Dispatch<SetStateAction<string>>
  setTitleEdited: Dispatch<SetStateAction<boolean>>
  projectId: string
  setProjectId: Dispatch<SetStateAction<string>>
  projects: Project[]
}

export function NewChatMetadataFields({
  title,
  setTitle,
  setTitleEdited,
  projectId,
  setProjectId,
  projects,
}: NewChatMetadataFieldsProps) {
  return (
    <div className="new-chat-fields">
      <label htmlFor="new-chat-title">{STRINGS.works.newChat.titleLabel}</label>
      <input
        id="new-chat-title"
        value={title}
        maxLength={200}
        onChange={(event) => {
          setTitle(event.currentTarget.value)
          setTitleEdited(true)
        }}
      />
      <label htmlFor="new-chat-project">{STRINGS.works.newChat.projectLabel}</label>
      <select
        id="new-chat-project"
        value={projectId}
        onChange={(event) => setProjectId(event.currentTarget.value)}
      >
        <option value="">{STRINGS.works.newChat.noProject}</option>
        {projects.map((project) => (
          <option key={project.id} value={project.id}>
            {project.title}
          </option>
        ))}
      </select>
    </div>
  )
}

export function NewChatPreview({ firstPreview }: { firstPreview: AttemptPreview | null }) {
  if (firstPreview === null || firstPreview.text == null || firstPreview.text === '') {
    return <p className="transcript-empty">{STRINGS.works.newChat.readyBody}</p>
  }
  return (
    <section className="provisional-preview" aria-label={STRINGS.works.newChat.unsavedPreview}>
      <p className="provisional-label">
        {STRINGS.works.newChat.unsavedPrefix}{' '}
        {STRINGS.works.newChat.firstAttemptStatus(firstPreview.status)}
      </p>
      <p>{firstPreview.text}</p>
    </section>
  )
}
