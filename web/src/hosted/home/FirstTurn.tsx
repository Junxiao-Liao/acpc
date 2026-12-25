import { UserMessage } from '../../features/conversation/transcript/Messages'
import { ReplyPreview } from '../conversation/ReplyPreview'
import type { AttemptPreview } from '../types'

export default function FirstTurn({
  text,
  preview,
}: {
  text: string
  preview: AttemptPreview | null
}) {
  return (
    <>
      <UserMessage text={text} />
      <ReplyPreview preview={preview ?? { status: 'starting' }} />
    </>
  )
}
