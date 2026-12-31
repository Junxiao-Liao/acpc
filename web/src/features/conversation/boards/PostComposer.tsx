import { type FormEvent, type KeyboardEvent, useState } from 'react'

import { PillButton } from '../../../interface/actions/PillButton'
import { coarsePointer } from '../../../interface/focus'
import { Menu, MenuChoices } from '../../../interface/overlays/Menu'
import { STRINGS } from '../../../strings'
import { SendButton } from '../composer/SendButton'
import { draftKey, takeDraft, useDraft } from '../useDraft'
import { type WorkerNode, workerActive } from '../workers'
import { useWorkers } from '../workers/WorkersContext'
import { useBoardsState } from './BoardsContext'
import { memberName } from './boardText'
import { LEAD_ON_BOARD, type PostToBoard, type SharedBoard } from './boardTypes'

const TEXT = STRINGS.boards
const EVERYONE = 'everyone'
const POST_BYTES = 2048

const isWorking = (
  workers: ReadonlyMap<string, WorkerNode>,
  leadWorks: boolean,
  member: string,
): boolean => {
  if (member === LEAD_ON_BOARD) return leadWorks
  const worker = workers.get(member)
  return worker !== undefined && workerActive(worker)
}

function RecipientMenu({
  board,
  chosen,
  onChange,
}: {
  board: SharedBoard
  chosen: string
  onChange: (member: string) => void
}) {
  const workers = useWorkers()
  const { leadWorks } = useBoardsState()
  const choices = [LEAD_ON_BOARD, ...board.workers].map((member) => ({
    value: member,
    label: memberName(workers, member),
    description: isWorking(workers, leadWorks, member) ? TEXT.atOnce : TEXT.notWorking,
  }))
  return (
    <Menu
      side="top"
      trigger={
        <PillButton opens>
          {chosen === EVERYONE ? TEXT.toEveryone : TEXT.recipient(memberName(workers, chosen))}
        </PillButton>
      }
    >
      <MenuChoices
        value={chosen}
        choices={[
          { value: EVERYONE, label: TEXT.everyone, description: TEXT.whenRead },
          ...choices,
        ]}
        onChange={onChange}
      />
    </Menu>
  )
}

export function PostComposer({
  board,
  post,
  onPosted,
}: {
  board: SharedBoard
  post: PostToBoard
  onPosted: () => void
}) {
  const workers = useWorkers()
  const { conversationKey } = useBoardsState()
  const [identity, , id] = conversationKey.split('\n')
  const key = draftKey(identity, `board ${board.name}`, id)
  const [text, setText] = useDraft(key)
  const [chosen, setChosen] = useState(EVERYONE)
  const [sending, setSending] = useState(false)
  const [note, setNote] = useState('')
  const bytes = new TextEncoder().encode(text.trim()).byteLength
  const tooLong = bytes > POST_BYTES
  const empty = text.trim() === ''

  const send = async (event: FormEvent) => {
    event.preventDefault()
    if (empty || tooLong || sending) return
    setSending(true)
    setNote('')
    const settle = takeDraft(key, text)
    try {
      const { finished = [] } = await post(
        board.name,
        text.trim(),
        chosen === EVERYONE ? [] : [chosen],
      )
      settle(true)
      if (finished.length > 0)
        setNote(TEXT.staysOnBoard(finished.map((id) => memberName(workers, id)).join(', ')))
      onPosted()
    } catch (error) {
      settle(false)
      setNote(error instanceof Error && error.message !== '' ? error.message : TEXT.notPosted)
    } finally {
      setSending(false)
    }
  }

  const keyDown = (event: KeyboardEvent<HTMLTextAreaElement>) => {
    if (event.key !== 'Enter' || event.shiftKey || event.nativeEvent.isComposing) return
    if (coarsePointer()) return
    event.preventDefault()
    event.currentTarget.form?.requestSubmit()
  }

  return (
    <form onSubmit={(event) => void send(event)}>
      <p role="status" className="px-3 pb-1.5 text-note text-text-secondary empty:hidden">
        {tooLong ? TEXT.tooLong(`${(Math.ceil((bytes / 1024) * 10) / 10).toFixed(1)} KB`) : note}
      </p>
      <div className="rounded-composer border border-border-strong bg-surface transition-colors focus-within:border-text-tertiary">
        <textarea
          rows={1}
          aria-label={TEXT.write}
          placeholder={TEXT.write}
          value={text}
          onChange={(event) => {
            setNote('')
            setText(event.target.value)
          }}
          onKeyDown={keyDown}
          className="field-sizing-content block max-h-[30dvh] min-h-7 w-full resize-none overflow-y-auto bg-transparent px-4 pt-3 pb-1 leading-6 outline-none touch:text-[1rem]"
        />
        <div className="flex items-center justify-between gap-1 px-2 pt-1 pb-2">
          <RecipientMenu board={board} chosen={chosen} onChange={setChosen} />
          <SendButton empty={empty} disabled={tooLong || sending} sending={sending} />
        </div>
      </div>
    </form>
  )
}
