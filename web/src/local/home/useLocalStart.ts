import type { ResearchRequest } from '../../features/conversation/research/researchTypes'
import { draftKey, moveDraft, takeDraft, useDraft } from '../../features/conversation/useDraft'
import {
  setFirstMessage,
  startPageIsShown,
  useFirstMessage,
} from '../../features/home/firstMessage'
import type { ModelChoice } from '../../features/models/modelChoices'
import { STRINGS } from '../../strings'
import { errorMessage, type LocalApi, replyError, requireData, requireSuccess } from '../api'

const startDraftIn = (folder: string | null): string => draftKey('local', 'start', folder ?? '')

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
  const send = async (textOverride?: string, research?: ResearchRequest): Promise<boolean> => {
    const text = textOverride ?? draft
    if (api === undefined || target === null || sentText !== null || text.trim() === '')
      return false
    setFirstMessage(startDraft, { sentText: text, notice: '' })
    const settle = takeDraft(startDraft, text)
    let sessionId: string
    try {
      sessionId = requireData(requireSuccess(await api.create(target.harness))).id
    } catch (error) {
      const problem = errorMessage(error, STRINGS.errors.local.startSessionDraftPreserved)
      settle(false)
      setFirstMessage(startDraft, { sentText: null, notice: problem })
      if (!startPageIsShown(startDraft)) onFailed(text, problem)
      return false
    }
    const problem = await firstMessageProblem(api, sessionId, target, text, research)
    settle(problem === null)
    moveDraft(startDraft, draftKey('local', 'session', sessionId))
    setFirstMessage(startDraft, { sentText: null })
    onStarted(sessionId, text, problem, startPageIsShown(startDraft))
    return problem === null
  }

  return { draft, setDraft, sentText, notice, send }
}
