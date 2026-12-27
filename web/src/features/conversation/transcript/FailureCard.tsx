import { Button } from '../../../interface/actions/Button'
import { LinkButton } from '../../../interface/actions/LinkButton'
import { ErrorNotice } from '../../../interface/feedback/ErrorNotice'
import { STRINGS } from '../../../strings'
import { useConversationContext } from '../ConversationContext'
import type { ResearchRequest } from '../research/researchTypes'

const TEXT = STRINGS.chat.failure
const REASONS: Readonly<Record<string, string>> = TEXT.reasons

const SIGN_IN =
  /\b(?:sign[- ]?in|log[- ]?in|logged out|auth\w*|unauthori[sz]ed|401|credential\w*)\b/i
const MODEL = /\b(?:model|quota|rate limit|usage limit|overloaded|context (?:window|length))\b/i

export function FailureCard({
  title = TEXT.title,
  reason,
  asked,
  askedResearch,
  latest,
}: {
  title?: string
  reason: string | undefined
  asked: string | undefined
  askedResearch?: ResearchRequest
  latest: boolean
}) {
  const { sendAgain, changeModel, signInAddress } = useConversationContext()
  const text = reason ?? ''
  const signIn = SIGN_IN.test(text) ? signInAddress : undefined
  const retry =
    asked === undefined || sendAgain === undefined
      ? undefined
      : () => sendAgain(asked, askedResearch)
  const otherModel = signIn === undefined && MODEL.test(text) ? changeModel : undefined
  const offers = latest && (signIn ?? retry ?? otherModel) !== undefined
  return (
    <ErrorNotice
      title={title}
      detail={REASONS[text] ?? reason}
      actions={
        offers ? (
          <>
            {signIn !== undefined && (
              <LinkButton href={signIn} variant="primary">
                {TEXT.signIn}
              </LinkButton>
            )}
            {retry !== undefined && (
              <Button variant={signIn === undefined ? 'primary' : 'secondary'} onClick={retry}>
                {STRINGS.common.actions.retry}
              </Button>
            )}
            {otherModel !== undefined && <Button onClick={otherModel}>{TEXT.changeModel}</Button>}
          </>
        ) : undefined
      }
    />
  )
}
