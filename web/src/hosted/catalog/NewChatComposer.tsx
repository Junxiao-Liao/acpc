import { useEffect, useRef, useState } from 'react'

import { Composer } from '../../features/conversation/composer/Composer'
import { draftKey, useDraft } from '../../features/conversation/useDraft'
import { createChat, submitCloud, HostedError } from './api'
import type { AttemptPreview, Project } from '../types'
import { useHosted } from '../auth/store'
import { finishNewChatCreation, reconcileNewChatFirstSend, watchNewChatFirstPreview } from './newChatFirstSend'
import { useNewChatCreationLifetime } from './useNewChatCreationLifetime'
import { NewChatMetadataFields, NewChatPreview } from './NewChatComposerSections'
import { STRINGS } from '../../strings'

export function NewChatComposer({
  identity,
  projects,
  onCreated,
}: {
  identity: string
  projects: Project[]
  onCreated: (chat: { kind: 'cloud'; id: string; title: string }) => void
}) {
  const draftId = draftKey(identity, 'cloud', 'new')
  const [draft, setDraft] = useDraft(draftId)
  const [title, setTitle] = useState<string>(STRINGS.works.newChat.defaultTitle)
  const [titleEdited, setTitleEdited] = useState(false)
  const [projectId, setProjectId] = useState('')
  const [sending, setSending] = useState(false)
  const [notice, setNotice] = useState('')
  const createdRef = useRef<{ id: string; requestId: string; text: string; title: string } | null>(null)
  const createIdRef = useRef<string | null>(null)
  const creatingRef = useRef(false)
  const lifetimeRef = useRef<AbortController | null>(null)
  const previewStreamRef = useRef<EventSource | null>(null)
  const [firstPreview, setFirstPreview] = useState<AttemptPreview | null>(null)
  const setIdentity = useHosted((state) => state.setIdentity)

  useEffect(() => {
    if (!titleEdited) {
      const derived = draft.trim().split(/\s+/).filter(Boolean).slice(0, 7).join(' ').slice(0, 80)
      setTitle(derived === '' ? STRINGS.works.newChat.defaultTitle : derived)
    }
  }, [draft, titleEdited])

  useNewChatCreationLifetime({
    identity,
    createdRef,
    createIdRef,
    creatingRef,
    lifetimeRef,
    previewStreamRef,
    setFirstPreview,
  })

  const send = async (): Promise<boolean> => {
    const original = draft
    const text = original.trim()
    if (text === '' || sending) return false
    if (!titleEdited) {
      const suggested = text.split(/\s+/).slice(0, 7).join(' ').slice(0, 80)
      if (suggested !== '') setTitle(suggested)
    }
    setSending(true)
    setNotice('')
    const signal = lifetimeRef.current?.signal
    if (signal === undefined || signal.aborted) return false
    try {
      let created = createdRef.current
      if (created === null) {
        if (creatingRef.current) return false
        creatingRef.current = true
        try {
          if (createIdRef.current === null) createIdRef.current = crypto.randomUUID()
          const requestedTitle = titleEdited ? title.trim() : text.split(/\s+/).slice(0, 7).join(' ').slice(0, 80) || STRINGS.works.newChat.defaultTitle
          const chat = await createChat(requestedTitle, projectId === '' ? null : projectId, createIdRef.current, signal)
          if (signal.aborted) return false
          created = { id: chat.id, requestId: crypto.randomUUID(), text, title: chat.title ?? requestedTitle }
          createdRef.current = created
        } finally {
          creatingRef.current = false
        }
      }
      if (created.text !== text) {
        created = { ...created, requestId: crypto.randomUUID(), text }
        createdRef.current = created
      }
      watchNewChatFirstPreview(previewStreamRef, setFirstPreview, created.id, created.requestId, signal)
      await submitCloud(created.id, text, 0, created.requestId, signal)
      if (signal.aborted) return false
      finishNewChatCreation(identity, draftId, created.id, original, created.title, setDraft, onCreated)
      return true
    } catch (error) {
      const created = createdRef.current
      const uncertain = created !== null && (!(error instanceof HostedError) || error.status >= 500 || error.status === 409)
      if (uncertain) {
        const outcome = await reconcileNewChatFirstSend(created.id, created.requestId, signal)
        if (signal.aborted) return false
        if (outcome === 'saved') {
          finishNewChatCreation(identity, draftId, created.id, original, created.title, setDraft, onCreated)
          return true
        }
        if (outcome === 'failed') {
          createdRef.current = { ...created, requestId: crypto.randomUUID() }
          setNotice(STRINGS.works.newChat.firstTurnFailed)
        } else if (outcome === 'unknown') setNotice(STRINGS.works.newChat.firstSendUnknown)
        else setNotice(STRINGS.works.newChat.firstSendUncertain)
        return false
      }
      if (error instanceof HostedError) {
        if (error.status === 401) setIdentity(null)
        else if (error.status === 413) setNotice(STRINGS.works.newChat.firstMessageTooLarge)
        else if (error.status === 503) setNotice(STRINGS.errors.hosted.runtimeUnavailable)
        else if (error.status === 409) setNotice(STRINGS.works.newChat.firstReplySaving)
        else setNotice(STRINGS.errors.hosted.createOrSendSavedChat)
      } else {
        setNotice(STRINGS.works.newChat.creationOutcomeUncertain)
      }
      return false
    } finally {
      if (!signal.aborted) setSending(false)
    }
  }

  return (
    <section className="new-chat-desk" aria-label={STRINGS.works.newChat.ariaLabel}>
      <div className="new-chat-heading">
        <div>
          <h1>{STRINGS.works.newChat.title}</h1>
          <p className="muted-block">{STRINGS.works.newChat.explanation}</p>
        </div>
        <NewChatMetadataFields
          title={title}
          setTitle={setTitle}
          setTitleEdited={setTitleEdited}
          projectId={projectId}
          setProjectId={setProjectId}
          projects={projects}
        />
      </div>
      <div className="new-chat-spacer">
        <NewChatPreview firstPreview={firstPreview} />
      </div>
      {notice !== '' && <p role="status" className="conversation-notice">{notice}</p>}
      <Composer
        draft={draft}
        setDraft={(value) => {
          setDraft(value)
          if (!titleEdited && value.trim() !== '') {
            setTitle(value.trim().split(/\s+/).slice(0, 7).join(' ').slice(0, 80))
          }
        }}
        onSend={send}
        disabled={false}
        sending={sending}
        placeholder={STRINGS.works.newChat.placeholder}
      />
    </section>
  )
}
