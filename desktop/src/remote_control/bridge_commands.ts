import type { Sidecar, SidecarReply } from '../local/local_sidecar'
import { STRINGS } from '../strings'

export type BridgeCommand = {
  type?: unknown
  request_id?: unknown
  text?: unknown
  research?: unknown
  turn_id?: unknown
  decision_id?: unknown
  decision?: unknown
  harness?: unknown
  model_id?: unknown
  tier?: unknown
  thought_level?: unknown
  mode_id?: unknown
  q?: unknown
  limit?: unknown
  board?: unknown
  after?: unknown
  to?: unknown
}

export const CONTROLS_REFRESHING_COMMANDS = new Set([
  'set_model',
  'set_thought_level',
  'set_mode',
  'switch_harness',
])

type BridgeCommandHandler = (
  sidecar: Sidecar,
  sessionId: string,
  message: BridgeCommand,
) => Promise<SidecarReply>

function withOptionalTier<T extends Record<string, unknown>>(
  body: T,
  tier: unknown,
): T & { tier?: string } {
  return typeof tier === 'string' && tier !== '' ? { ...body, tier } : body
}

function clampFileSearchLimit(rawLimit: unknown): number {
  const requestedLimit = typeof rawLimit === 'number' && Number.isInteger(rawLimit) ? rawLimit : 100
  return Math.min(Math.max(requestedLimit, 1), 100)
}

const boardPosts = (sessionId: string, board: unknown): string =>
  `/api/sessions/${sessionId}/boards/${encodeURIComponent(String(board))}/posts`

const BRIDGE_COMMAND_HANDLERS: Record<string, BridgeCommandHandler> = {
  submit_prompt: (sidecar, sessionId, message) =>
    sidecar.request('POST', `/api/sessions/${sessionId}/prompts`, {
      text: message.text,
      ...(message.research === undefined ? {} : { research: message.research }),
    }),
  cancel_turn: (sidecar, sessionId, message) =>
    sidecar.request('POST', `/api/sessions/${sessionId}/turns/${String(message.turn_id)}/cancel`),
  resolve_permission: (sidecar, sessionId, message) =>
    sidecar.request(
      'POST',
      `/api/sessions/${sessionId}/permissions/${String(message.decision_id)}`,
      {
        decision: message.decision,
      },
    ),
  get_form: (sidecar, sessionId, message) =>
    sidecar.request('GET', `/api/sessions/${sessionId}/forms/${String(message.decision_id)}`),
  resolve_form: (sidecar, sessionId, message) =>
    sidecar.request(
      'POST',
      `/api/sessions/${sessionId}/forms/${String(message.decision_id)}`,
      message.decision,
    ),
  switch_harness: (sidecar, sessionId, message) =>
    sidecar.request('POST', `/api/sessions/${sessionId}/switch`, { harness: message.harness }),
  set_model: (sidecar, sessionId, message) =>
    sidecar.request(
      'POST',
      `/api/sessions/${sessionId}/model`,
      withOptionalTier({ model_id: message.model_id }, message.tier),
    ),
  set_thought_level: (sidecar, sessionId, message) =>
    sidecar.request(
      'POST',
      `/api/sessions/${sessionId}/effort`,
      withOptionalTier({ thought_level: message.thought_level }, message.tier),
    ),
  set_mode: (sidecar, sessionId, message) =>
    sidecar.request('POST', `/api/sessions/${sessionId}/mode`, { mode_id: message.mode_id }),
  list_boards: (sidecar, sessionId) => sidecar.request('GET', `/api/sessions/${sessionId}/boards`),
  read_board: (sidecar, sessionId, message) =>
    sidecar.request(
      'GET',
      `${boardPosts(sessionId, message.board)}?after=${Number(message.after) || 0}`,
    ),
  post_to_board: (sidecar, sessionId, message) =>
    sidecar.request('POST', boardPosts(sessionId, message.board), {
      text: message.text,
      ...(message.to === undefined ? {} : { to: message.to }),
    }),
  search_files: (sidecar, sessionId, message) => {
    const query = typeof message.q === 'string' ? message.q : ''
    const limit = clampFileSearchLimit(message.limit)
    return sidecar.request(
      'GET',
      `/api/sessions/${sessionId}/files?q=${encodeURIComponent(query)}&limit=${limit}`,
    )
  },
}

export async function fetchBridgeControls(
  sidecar: Sidecar,
  sessionId: string,
): Promise<unknown | null> {
  try {
    const reply = await sidecar.request('GET', `/api/sessions/${sessionId}/controls`)
    if (
      reply.status >= 200 &&
      reply.status < 300 &&
      reply.data !== null &&
      typeof reply.data === 'object'
    ) {
      return reply.data
    }
  } catch {}
  return null
}

export async function executeBridgeCommand(
  sidecar: Sidecar,
  sessionId: string,
  message: BridgeCommand,
): Promise<SidecarReply> {
  if (typeof message.type !== 'string' || !Object.hasOwn(BRIDGE_COMMAND_HANDLERS, message.type)) {
    return { status: 501, data: null, error: STRINGS.bridge.unknownCommand }
  }
  return BRIDGE_COMMAND_HANDLERS[message.type](sidecar, sessionId, message)
}
