import { memo } from 'react'

import { STRINGS } from '../../../strings'
import { harnessName } from '../../models/agentNames'
import { SwarmLine } from '../boards/SwarmLine'
import { ResearchView } from '../research/ResearchView'
import { StepGroup } from '../steps/StepGroup'
import type { RowOf } from '../timeline/rows'
import { sameRows } from '../timeline/sameRows'
import { type Block, blocksOf, type Turn } from '../timeline/turns'
import { FailureCard } from './FailureCard'
import { AnswersLine, QuietLine } from './Lines'
import { AgentMessage, MessageActions, UserMessage } from './Messages'
import { PlanCard } from './PlanCard'
import { WorkerCards } from './WorkerCards'
import { WorkerMessage } from './WorkerMessage'

type TurnViewProps = {
  turn: Turn
  asker?: string
  active: boolean
  latest: boolean
}

const promptOf = (turn: Turn): RowOf<'prompt'> | undefined => {
  const first = turn.rows[0]
  return first?.kind === 'prompt' ? first : undefined
}

function SingleRow({
  row,
  asker,
  asked,
  growing,
  latest,
}: {
  row: Extract<Block, { kind: 'row' }>['row']
  asker: string | undefined
  asked: string | undefined
  growing: boolean
  latest: boolean
}) {
  switch (row.kind) {
    case 'prompt':
      return <UserMessage text={row.text} at={row.at} label={asker} />
    case 'message':
      return <AgentMessage text={row.text} growing={growing} />
    case 'worker_message':
      return <WorkerMessage row={row} />
    case 'swarm':
      return <SwarmLine name={row.board} />
    case 'plan':
      return <PlanCard row={row} />
    case 'research':
      return <ResearchView research={row.research} latest={latest} />
    case 'notice':
      return <QuietLine>{row.text}</QuietLine>
    case 'harness':
      return (
        <QuietLine>{STRINGS.chat.conversation.switchedHarness(harnessName(row.harness))}</QuietLine>
      )
    case 'answers':
      return <AnswersLine row={row} />
    case 'stopped':
      return <QuietLine>{STRINGS.chat.turnControls.replyCancelled}</QuietLine>
    case 'unanswered':
      return <QuietLine>{STRINGS.chat.turnControls.noAnswer}</QuietLine>
    case 'failed':
      return <FailureCard reason={row.reason} asked={asked} latest={latest} />
  }
}

function BlockView({
  block,
  turn,
  asker,
  active,
  latest,
}: TurnViewProps & {
  block: Block
}) {
  if (block.kind === 'steps') return <StepGroup rows={block.rows} active={active} />
  if (block.kind === 'workers') return <WorkerCards rows={block.rows} />
  return (
    <SingleRow
      row={block.row}
      asker={asker}
      asked={promptOf(turn)?.text}
      growing={active}
      latest={latest && !active}
    />
  )
}

export const TurnView = memo(
  function TurnView({ turn, asker, active, latest }: TurnViewProps) {
    const blocks = blocksOf(turn.rows)
    const answer = turn.rows.findLast((row) => row.kind === 'message')
    const finished = answer?.kind === 'message' && answer.text.trim() !== '' && !active
    return (
      <li
        data-turn={turn.key}
        className={latest ? 'turn group/turn' : 'turn turn-earlier group/turn'}
      >
        {blocks.map((block, index) => (
          <BlockView
            key={block.key}
            block={block}
            turn={turn}
            asker={asker}
            active={active && index === blocks.length - 1}
            latest={latest}
          />
        ))}
        {finished && (
          <MessageActions
            text={answer.text}
            at={answer.at}
            revealedBy={latest ? 'always' : 'turn'}
          />
        )}
      </li>
    )
  },
  (before, after) =>
    before.active === after.active &&
    before.latest === after.latest &&
    before.turn.key === after.turn.key &&
    sameRows(before.turn.rows, after.turn.rows),
)
