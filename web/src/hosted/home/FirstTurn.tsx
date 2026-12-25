import { UserMessage } from '../../features/conversation/transcript/Messages'
import { PreviewedReply } from '../conversation/PreviewedReply'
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
      <PreviewedReply preview={preview ?? { status: 'starting' }} />
    </>
  )
}
