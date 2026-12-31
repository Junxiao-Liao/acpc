import { ArrowRight } from 'lucide-react'

import { clockTime } from '../../../interface/clockTime'
import { Icon } from '../../../interface/Icon'
import { STRINGS } from '../../../strings'
import { PanelPage } from '../../frame/SidePanel'
import { useConversationContext } from '../ConversationContext'
import { JumpButton } from '../JumpButton'
import { Markdown } from '../markdown/Markdown'
import { PanelMenu } from '../panel/PanelMenu'
import { useConversationScroll } from '../useConversationScroll'
import type { WorkerTreeRow } from '../workers'
import { useWorkers } from '../workers/WorkersContext'
import { useBoardsState } from './BoardsContext'
import { boardTitle, boardTotals, memberName } from './boardText'
import type { BoardPost, SharedBoard } from './boardTypes'
import { PostComposer } from './PostComposer'

const TEXT = STRINGS.boards

function Author({ member }: { member: string }) {
  const workers = useWorkers()
  const { openWorker } = useConversationContext()
  const name = memberName(workers, member)
  if (!workers.has(member) || openWorker === undefined)
    return <span className="shrink-0 font-medium">{name}</span>
  return (
    <button
      type="button"
      onClick={() => openWorker(member)}
      className="relative min-w-0 truncate rounded-control font-medium leading-6 hover:underline touch:after:absolute touch:after:-inset-2"
    >
      {name}
    </button>
  )
}

function Post({ post }: { post: BoardPost }) {
  const workers = useWorkers()
  const to = (post.to ?? []).map((member) => memberName(workers, member)).join(', ')
  return (
    <li
      data-turn={`${post.posted_at_ms}-${post.number}`}
      className="border-t border-border px-4 py-3 first:border-t-0"
    >
      <div className="flex h-6 items-center gap-1.5 leading-6">
        <Author member={post.from} />
        {to !== '' && (
          <span className="flex min-w-0 items-center gap-1.5 text-text-secondary">
            <Icon icon={ArrowRight} className="size-3.5 text-text-tertiary" />
            <span className="sr-only">{TEXT.to}</span>
            <span className="truncate">{to}</span>
          </span>
        )}
        <time
          dateTime={new Date(post.posted_at_ms).toISOString()}
          className="ml-auto shrink-0 pl-2 text-meta text-text-tertiary tabular-nums"
        >
          {clockTime(post.posted_at_ms)}
        </time>
      </div>
      <div className="text-text-secondary">
        <Markdown source={post.text} quiet />
      </div>
    </li>
  )
}

export function BoardPanel({
  board,
  workerRows,
  onOpenWorker,
  onOpenDetails,
  onClose,
}: {
  board: SharedBoard
  workerRows: readonly WorkerTreeRow[]
  onOpenWorker: (workerId: string) => void
  onOpenDetails: () => void
  onClose: () => void
}) {
  const { conversationKey, post } = useBoardsState()
  const key = `${conversationKey}\n${board.name}`
  const scroll = useConversationScroll(key, true, board.posts)
  return (
    <PanelPage
      title={boardTitle(board.name)}
      menu={
        <PanelMenu
          current={board.name}
          rows={workerRows}
          onOpenWorker={onOpenWorker}
          onOpenDetails={onOpenDetails}
        />
      }
      detail={boardTotals(useWorkers(), board)}
      scroll={scroll}
      jump={scroll.away && <JumpButton label={TEXT.latest} go={scroll.follow} />}
      footer={
        board.takesPosts && post !== undefined ? (
          <PostComposer board={board} post={post} onPosted={scroll.follow} />
        ) : undefined
      }
      onClose={onClose}
    >
      <div ref={scroll.contentRef}>
        {board.posts.length === 0 ? (
          <p className="px-4 py-12 text-center text-text-tertiary">{TEXT.noPosts}</p>
        ) : (
          <ol aria-label={TEXT.postList}>
            {board.posts.map((entry) => (
              <Post key={`${entry.posted_at_ms}-${entry.number}`} post={entry} />
            ))}
          </ol>
        )}
      </div>
    </PanelPage>
  )
}
