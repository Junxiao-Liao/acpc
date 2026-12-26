import type { Route } from '../../features/navigation/routes'
import { STRINGS } from '../../strings'
import type { Conversation, RemoteWorkSummary, SecretSummary } from '../types'

const PAGES = { cloud: 'chat', secret: 'temporary', work: 'session' } as const

type ConversationRoute = Extract<Route, { page: 'chat' | 'temporary' | 'session' }>

export const conversationRoute = ({
  kind,
  id,
}: Pick<Conversation, 'kind' | 'id'>): ConversationRoute => ({ page: PAGES[kind], id })

export const secretConversation = ({ id, title }: SecretSummary): Conversation => ({
  kind: 'secret',
  id,
  title: title ?? STRINGS.frame.temporary,
})

export const workConversation = (work: RemoteWorkSummary): Conversation => ({
  kind: 'work',
  id: work.id,
  title: work.title,
  origin: work.origin,
  harness: work.harness,
  computer: work.computer,
  cwd: work.cwd,
  controls: work.controls,
  bridge_capabilities: work.bridge_capabilities,
  offline: !work.active,
})
