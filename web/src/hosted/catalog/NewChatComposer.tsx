import { useEffect, useRef, useState } from 'react'

import { Composer } from '../../features/conversation/composer/Composer'
import { draftKey, useDraft } from '../../features/conversation/useDraft'
import { STRINGS } from '../../strings'
import { useHosted } from '../auth/store'
import type { AttemptPreview, Project } from '../types'
import { createChat, HostedError, submitCloud } from './api'
import { NewChatMetadataFields, NewChatPreview } from './NewChatComposerSections'
import {
  finishNewChatCreation,
  reconcileNewChatFirstSend,
  watchNewChatFirstPreview,
} from './newChatFirstSend'
import { useNewChatCreationLifetime } from './useNewChatCreationLifetime'

type CreatedChat = { id: string; requestId: string; text: string; title: string }

function suggestedChatTitle(text: string): string {
  return text.split(/\s+/).filter(Boolean).slice(0, 7).join(' ').slice(0, 80)
}

function createErrorNotice(error: unknown, setIdentity: (identity: null) => void): string | null {
  if (!(error instanceof HostedError)) return STRINGS.works.newChat.creationOutcomeUncertain
  if (error.status === 401) {
    setIdentity(null)
    return null
  }
  if (error.status === 413) return STRINGS.works.newChat.firstMessageTooLarge
  if (error.status === 503) return STRINGS.errors.hosted.runtimeUnavailable
  if (error.status === 409) return STRINGS.works.newChat.firstReplySaving
  return STRINGS.errors.hosted.createOrSendSavedChat
}

async function ensureCreatedChat(params: {
  createdRef: { current: CreatedChat | null }
  createIdRef: { current: string | null }
  creatingRef: { current: boolean }
  titleEdited: boolean
  title: string
  text: string
  projectId: string
  signal: AbortSignal
}): Promise<CreatedChat | null> {
  const existing = params.createdRef.current
  if (existing !== null) {
    if (existing.text === params.text) return existing
    const updated = { ...existing, requestId: crypto.randomUUID(), text: params.text }
    params.createdRef.current = updated
    return updated
  }
  if (params.creatingRef.current) return null
  params.creatingRef.current = true
  try {
    if (params.createIdRef.current === null) params.createIdRef.current = crypto.randomUUID()
    const requestedTitle = params.titleEdited
      ? params.title.trim()
      : suggestedChatTitle(params.text) || STRINGS.works.newChat.defaultTitle
    const chat = await createChat(
      requestedTitle,
      params.projectId === '' ? null : params.projectId,
      params.createIdRef.current,
      params.signal,
    )
    if (params.signal.aborted) return null
    const created = {
      id: chat.id,
      requestId: crypto.randomUUID(),
      text: params.text,
      title: chat.title ?? requestedTitle,
    }
    params.createdRef.current = created
    return created
  } finally {
    params.creatingRef.current = false
  }
}

async function handleNewChatSendError(params: {
  error: unknown
  createdRef: { current: CreatedChat | null }
  identity: string
  draftId: string
  original: string
  signal: AbortSignal
  setDraft: (value: string) => void
  onCreated: (chat: { kind: 'cloud'; id: string; title: string }) => void
  setNotice: (message: string) => void
  setIdentity: (identity: null) => void
}): Promise<boolean> {
  const created = params.createdRef.current
  const uncertain =
    created !== null &&
    (!(params.error instanceof HostedError) ||
      params.error.status >= 500 ||
      params.error.status === 409)
  if (uncertain) {
    const outcome = await reconcileNewChatFirstSend(created.id, created.requestId, params.signal)
    if (params.signal.aborted) return false
    if (outcome === 'saved') {
      finishNewChatCreation(
        params.identity,
        params.draftId,
        created.id,
        params.original,
        created.title,
        params.setDraft,
        params.onCreated,
      )
      return true
    }
    if (outcome === 'failed') {
      params.createdRef.current = { ...created, requestId: crypto.randomUUID() }
      params.setNotice(STRINGS.works.newChat.firstTurnFailed)
    } else if (outcome === 'unknown') params.setNotice(STRINGS.works.newChat.firstSendUnknown)
    else params.setNotice(STRINGS.works.newChat.firstSendUncertain)
    return false
  }
  const notice = createErrorNotice(params.error, params.setIdentity)
  if (notice !== null) params.setNotice(notice)
  return false
}

export function NewChatComposer(props: {
  identity: string
  projects: Project[]
  onCreated: (chat: { kind: 'cloud'; id: string; title: string }) => void
}) {
  return <NewChatComposerBody key={props.identity} {...props} />
}

function NewChatComposerBody({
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
  const createdRef = useRef<CreatedChat | null>(null)
  const createIdRef = useRef<string | null>(null)
  const creatingRef = useRef(false)
  const lifetimeRef = useRef<AbortController | null>(null)
  const previewStreamRef = useRef<EventSource | null>(null)
  const [firstPreview, setFirstPreview] = useState<AttemptPreview | null>(null)
  const setIdentity = useHosted((state) => state.setIdentity)

  useEffect(() => {
    if (!titleEdited) {
      const derived = suggestedChatTitle(draft)
      setTitle(derived === '' ? STRINGS.works.newChat.defaultTitle : derived)
    }
  }, [draft, titleEdited])

  useNewChatCreationLifetime({
    createdRef,
    createIdRef,
    creatingRef,
    lifetimeRef,
    previewStreamRef,
    setFirstPreview,
  })

  const applyAutoTitle = (value: string) => {
    if (titleEdited) return
    const suggested = suggestedChatTitle(value)
    if (suggested !== '') setTitle(suggested)
  }

  const send = async (): Promise<boolean> => {
    const original = draft
    const text = original.trim()
    const signal = lifetimeRef.current?.signal
    if (text === '' || sending || signal === undefined || signal.aborted) return false
    applyAutoTitle(text)
    setSending(true)
    setNotice('')
    try {
      const created = await ensureCreatedChat({
        createdRef,
        createIdRef,
        creatingRef,
        titleEdited,
        title,
        text,
        projectId,
        signal,
      })
      if (created === null) return false
      watchNewChatFirstPreview(
        previewStreamRef,
        setFirstPreview,
        created.id,
        created.requestId,
        signal,
      )
      await submitCloud(created.id, text, 0, created.requestId, signal)
      if (signal.aborted) return false
      finishNewChatCreation(
        identity,
        draftId,
        created.id,
        original,
        created.title,
        setDraft,
        onCreated,
      )
      return true
    } catch (error) {
      return await handleNewChatSendError({
        error,
        createdRef,
        identity,
        draftId,
        original,
        signal,
        setDraft,
        onCreated,
        setNotice,
        setIdentity,
      })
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
      {notice !== '' && (
        <p role="status" className="conversation-notice">
          {notice}
        </p>
      )}
      <Composer
        draft={draft}
        setDraft={(value) => {
          setDraft(value)
          if (!titleEdited && value.trim() !== '') {
            setTitle(suggestedChatTitle(value))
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
