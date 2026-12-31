import { Suspense, useMemo, useState } from 'react'
import { useTaskChoices } from '../../features/conversation/boards/useTaskChoices'
import { ConversationFrame } from '../../features/conversation/ConversationFrame'
import { COMPOSER_AREA_ID, Composer } from '../../features/conversation/composer/Composer'
import { Page } from '../../features/frame/Page'
import { Greeting } from '../../features/home/Greeting'
import { type Suggestion, Suggestions } from '../../features/home/Suggestions'
import { ModelMenu } from '../../features/models/ModelMenu'
import type { ModelChoice } from '../../features/models/modelChoices'
import { folderName } from '../../features/navigation/folderNames'
import { loadAhead } from '../../features/navigation/loadAhead'
import { LoadProblem } from '../../interface/feedback/LoadProblem'
import { STRINGS } from '../../strings'
import { hasWorkers } from '../api'
import { modelGroups } from '../models/harnessModels'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { FirstHarness } from './FirstHarness'
import { FolderMenu } from './FolderMenu'
import { usualTarget } from './startTargets'
import { useLocalStart } from './useLocalStart'

const FirstTurn = loadAhead(async () => (await import('../../hosted/home/FirstTurn')).default)

export function LocalStart({ workspace }: { workspace: LocalWorkspaceState }) {
  const { api, harnesses, settings, folder } = workspace
  const [chosen, setChosen] = useState<ModelChoice | null>(null)
  const groups = useMemo(() => modelGroups(harnesses), [harnesses])
  const known = harnesses?.some(({ id }) => id === chosen?.harness) === true
  const target = known ? chosen : usualTarget(harnesses ?? [], settings)
  const start = useLocalStart({
    api,
    folder,
    target,
    onStarted: workspace.started,
    onFailed: workspace.startFailed,
  })
  const waiting = start.sentText !== null
  const { research, swarm, sendWith } = useTaskChoices({
    research: true,
    swarm: hasWorkers(settings) && api?.boards !== undefined,
  })
  const suggested = (suggestion: Suggestion) => {
    if (suggestion.research === true) research?.choose('standard')
    start.setDraft(suggestion.text)
    document.getElementById(COMPOSER_AREA_ID)?.focus()
  }
  if (workspace.problem !== undefined)
    return (
      <Page title="">
        <LoadProblem {...workspace.problem} />
      </Page>
    )
  if (harnesses?.length === 0) return <FirstHarness workspace={workspace} />
  const openOther = api?.openOtherFolder
  return (
    <ConversationFrame
      label={STRINGS.frame.newSession}
      title={STRINGS.frame.newSession}
      intro={
        waiting ? undefined : (
          <Greeting
            title={
              folder === null
                ? STRINGS.home.greeting
                : STRINGS.home.greetingInFolder(folderName(folder))
            }
          />
        )
      }
      below={
        !waiting &&
        start.draft === '' &&
        research?.depth === null &&
        swarm?.chosen !== true && (
          <Suggestions suggestions={STRINGS.home.folderSuggestions} onChoose={suggested} />
        )
      }
      footer={
        <Composer
          draft={start.draft}
          setDraft={start.setDraft}
          onSend={(text) => sendWith(text ?? start.draft, start.send)}
          research={research}
          swarm={swarm}
          sending={waiting}
          canSend={harnesses !== null}
          focusOnOpen
          placeholder={STRINGS.home.placeholder}
          problem={start.notice === '' ? undefined : start.notice}
          tools={
            folder !== null && (
              <FolderMenu
                folder={folder}
                onOpenOther={openOther === undefined ? undefined : () => void openOther()}
              />
            )
          }
          control={
            <ModelMenu
              source={{ kind: 'known', groups }}
              current={{ harness: target?.harness, model: target?.id, givenName: target?.name }}
              disabled={harnesses === null || waiting}
              onChoose={async (choice) => {
                setChosen(choice)
                return true
              }}
            />
          }
        />
      }
    >
      <Suspense>{start.sentText !== null && <FirstTurn text={start.sentText} />}</Suspense>
    </ConversationFrame>
  )
}
