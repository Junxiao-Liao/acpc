import { useEffect, useRef, useState } from 'react'

import { Composer } from '../features/conversation/Composer'
import { draftKey, getDraft, moveDraft, useDraft } from '../features/conversation/useDraft'
import { createChat, fetchAttempt, submitCloud, HostedError } from './api'
import type { AttemptPreview, Project } from './types'
import { useHosted } from './store'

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
  const [title, setTitle] = useState('Saved chat')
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
      setTitle(derived === '' ? 'Saved chat' : derived)
    }
  }, [draft, titleEdited])

  useEffect(() => {
    const controller = new AbortController()
    lifetimeRef.current = controller
    createdRef.current = null
    createIdRef.current = null
    creatingRef.current = false
    setFirstPreview(null)
    return () => {
      controller.abort()
      lifetimeRef.current = null
      createdRef.current = null
      creatingRef.current = false
      previewStreamRef.current?.close()
      previewStreamRef.current = null
    }
  }, [identity])

  const finishCreated = (chatId: string, original: string, title: string) => {
    const targetKey = draftKey(identity, 'cloud', chatId)
    const current = getDraft(draftId)
    if (current !== original && current.trim() !== '' && getDraft(targetKey) === '') moveDraft(draftId, targetKey)
    setDraft('')
    onCreated({ kind: 'cloud', id: chatId, title })
  }

  const watchFirstPreview = (chatId: string, requestId: string, signal: AbortSignal) => {
    previewStreamRef.current?.close()
    let expectedTurn: string | null = null
    const stream = new EventSource(`/api/cloud/chats/${encodeURIComponent(chatId)}/preview`)
    previewStreamRef.current = stream
    stream.addEventListener('preview', (frame) => {
      if (signal.aborted) return
      try {
        const value = JSON.parse((frame as MessageEvent).data as string) as AttemptPreview
        if (typeof value.request_id === 'string') {
          if (value.request_id !== requestId) return
          if (typeof value.turn_id === 'string') expectedTurn = value.turn_id
        } else if (expectedTurn === null || value.turn_id !== expectedTurn) return
        if (typeof value.status === 'string' && value.status !== 'idle') setFirstPreview(value)
        if (value.status === 'saved' || value.status === 'failed') {
          stream.close()
          if (previewStreamRef.current === stream) previewStreamRef.current = null
        }
      } catch {
        return
      }
    })
    stream.onerror = () => {
      if (stream.readyState === EventSource.CLOSED && previewStreamRef.current === stream) previewStreamRef.current = null
    }
  }

  const reconcileFirstSend = async (chatId: string, requestId: string, signal: AbortSignal): Promise<'saved' | 'failed' | 'unknown' | 'uncertain'> => {
    for (let attempt = 0; attempt < 12; attempt += 1) {
      try {
        if (signal.aborted) return 'uncertain'
        const state = await fetchAttempt(chatId, requestId, signal)
        if (state.status === 'saved') return 'saved'
        if (state.status === 'failed') return 'failed'
        if (state.status === 'unknown') return 'unknown'
      } catch (error) {
        if (error instanceof HostedError && error.status === 404) return 'uncertain'
      }
      await new Promise((resolve) => window.setTimeout(resolve, 500))
    }
    return 'uncertain'
  }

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
          const requestedTitle = titleEdited ? title.trim() : text.split(/\s+/).slice(0, 7).join(' ').slice(0, 80) || 'Saved chat'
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
      watchFirstPreview(created.id, created.requestId, signal)
      await submitCloud(created.id, text, 0, created.requestId, signal)
      if (signal.aborted) return false
      finishCreated(created.id, original, created.title)
      return true
    } catch (error) {
      const created = createdRef.current
      const uncertain = created !== null && (!(error instanceof HostedError) || error.status >= 500 || error.status === 409)
      if (uncertain) {
        const outcome = await reconcileFirstSend(created.id, created.requestId, signal)
        if (signal.aborted) return false
        if (outcome === 'saved') {
          finishCreated(created.id, original, created.title)
          return true
        }
        if (outcome === 'failed') {
          createdRef.current = { ...created, requestId: crypto.randomUUID() }
          setNotice('The first turn failed before it was saved. Edit or send the preserved draft again.')
        } else if (outcome === 'unknown') setNotice('The first send outcome is unknown. Open the created chat and verify it before trying again; no automatic replay was attempted.')
        else setNotice('The first send outcome is uncertain. Open the created chat and verify it before trying again; the draft is preserved.')
        return false
      }
      if (error instanceof HostedError) {
        if (error.status === 401) setIdentity(null)
        else if (error.status === 413) setNotice('The first message exceeds the configured model capacity. Shorten it, then try again.')
        else if (error.status === 503) setNotice('Hosted runtime unavailable. Check the host capacity configuration.')
        else if (error.status === 409) setNotice('The first reply is already being saved. Open the chat to verify it before retrying.')
        else setNotice('Could not create or send the saved chat. The draft is preserved; retry will reuse the created chat when available.')
      } else {
        setNotice('The outcome is uncertain. Retry only after checking whether the chat was created; the draft is preserved.')
      }
      return false
    } finally {
      if (!signal.aborted) setSending(false)
    }
  }

  return (
    <section className="new-chat-desk" aria-label="New saved chat">
      <div className="new-chat-heading">
        <div>
          <h1>New saved chat</h1>
          <p className="muted-block">Saved on this host. The chat is created once when you send the first message.</p>
        </div>
        <div className="new-chat-fields">
          <label htmlFor="new-chat-title">Title</label>
          <input
            id="new-chat-title"
            value={title}
            maxLength={200}
            onChange={(event) => {
              setTitle(event.currentTarget.value)
              setTitleEdited(true)
            }}
          />
          <label htmlFor="new-chat-project">Project</label>
          <select id="new-chat-project" value={projectId} onChange={(event) => setProjectId(event.currentTarget.value)}>
            <option value="">No project</option>
            {projects.map((project) => (
              <option key={project.id} value={project.id}>{project.title}</option>
            ))}
          </select>
        </div>
      </div>
      <div className="new-chat-spacer">
        {firstPreview === null || firstPreview.text == null || firstPreview.text === '' ? (
          <p className="transcript-empty">Write the first note. It will be saved as a hosted chat.</p>
        ) : (
          <section className="provisional-preview" aria-label="Unsaved first reply preview">
            <p className="provisional-label">Unsaved · {firstPreview.status === 'starting' ? 'Starting' : firstPreview.status === 'compacting' ? 'Compacting' : firstPreview.status === 'saving' ? 'Saving' : 'Generating'}</p>
            <p>{firstPreview.text}</p>
          </section>
        )}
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
        placeholder="Start a saved chat…"
      />
    </section>
  )
}
