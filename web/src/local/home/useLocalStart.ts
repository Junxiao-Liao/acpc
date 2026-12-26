import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import {
  clearDraftIfUnchanged,
  draftKey,
  getDraft,
  moveDraft,
  useDraft,
  writeDraft,
} from '../../features/conversation/useDraft'
import {
  setFirstMessage,
  startPageIsShown,
  useFirstMessage,
} from '../../features/home/firstMessage'
import type { ModelChoice } from '../../features/models/modelChoices'
import { STRINGS } from '../../strings'
import { errorMessage, type LocalApi, replyError, requireData, requireSuccess } from '../api'

const startDraftIn = (folder: string | null): string => draftKey('local', 'start', folder ?? '')

function moveStartDraft(
  startDraft: string,
  sessionId: string,
  sent: string,
  accepted: boolean,
): void {
  const sessionDraft = draftKey('local', 'session', sessionId)
  const current = getDraft(startDraft)
  if (accepted && current === sent) {
    clearDraftIfUnchanged(startDraft, sent)
    return
  }
  if (current === '') {
    if (!accepted) writeDraft(sessionDraft, sent)
    return
  }
  moveDraft(startDraft, sessionDraft)
}

async function firstMessageProblem(
  api: LocalApi,
  sessionId: string,
  target: ModelChoice,
  text: string,
  research: ResearchRequest | undefined,
): Promise<string | null> {
  try {
    if (target.id !== '') {
      const changed = await api.setModel(sessionId, target.id)
      if (changed.status !== 200) return replyError(changed, STRINGS.errors.local.changeModel)
    }
    const reply = await api.prompt(sessionId, text, research)
    return reply.status === 202
      ? null
      : replyError(reply, STRINGS.works.localStart.firstMessageRejected)
  } catch {
    return STRINGS.works.localStart.firstMessageUncertain
  }
}

export function useLocalStart({
  api,
  folder,
  target,
  onStarted,
  onFailed,
}: {
  api: LocalApi | undefined
  folder: string | null
  target: ModelChoice | null
  onStarted: (id: string, firstMessage: string, problem: string | null, shown: boolean) => void
  onFailed: (firstMessage: string, problem: string) => void
}) {
  const startDraft = startDraftIn(folder)
  const [draft, setDraft] = useDraft(startDraft)
  const { sentText, notice } = useFirstMessage(startDraft)
  const sending = sentText !== null

  const send = async (textOverride?: string, research?: ResearchRequest): Promise<boolean> => {
    const text = textOverride ?? draft
    if (api === undefined || target === null || sending || text.trim() === '') return false
    setFirstMessage(startDraft, { sentText: text, notice: '' })
    let sessionId: string
    try {
      sessionId = requireData(requireSuccess(await api.create(target.harness))).id
    } catch (error) {
      const problem = errorMessage(error, STRINGS.errors.local.startSessionDraftPreserved)
      setFirstMessage(startDraft, { sentText: null, notice: problem })
      if (!startPageIsShown(startDraft)) onFailed(text, problem)
      return false
    }
    const problem = await firstMessageProblem(api, sessionId, target, text, research)
    moveStartDraft(startDraft, sessionId, text, problem === null)
    setFirstMessage(startDraft, { sentText: null })
    onStarted(sessionId, text, problem, startPageIsShown(startDraft))
    return problem === null
  }

  return { draft, setDraft, sending, notice, send }
}
