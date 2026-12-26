import { PreviewedReply } from '../conversation/PreviewedReply'

export default function FirstTurn({ text }: { text: string }) {
  return <PreviewedReply preview={{ status: 'starting', prompt: text }} />
}
