import { useMemo, useState } from 'react'

import { ConversationFrame } from '../../features/conversation/ConversationFrame'
import { COMPOSER_AREA_ID, Composer } from '../../features/conversation/composer/Composer'
import { useResearchChoice } from '../../features/conversation/research/useResearchChoice'
import { Page } from '../../features/frame/Page'
import { Greeting } from '../../features/home/Greeting'
import { type Suggestion, Suggestions } from '../../features/home/Suggestions'
import { ModelMenu } from '../../features/models/ModelMenu'
import type { ModelChoice } from '../../features/models/modelChoices'
import { folderName } from '../../features/navigation/folderNames'
import { Button } from '../../interface/actions/Button'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { STRINGS } from '../../strings'
import { modelGroups } from '../models/harnessModels'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { FirstHarness } from './FirstHarness'
import { FolderMenu } from './FolderMenu'
import { usualTarget } from './startTargets'
import { useLocalStart } from './useLocalStart'

function HostUnreachable({ onRetry }: { onRetry: () => void }) {
  return (
    <Page title="">
      <EmptyState
        title={STRINGS.works.localWorkspace.unreachable}
        action={
          <Button variant="primary" onClick={onRetry}>
            {STRINGS.common.actions.retry}
          </Button>
        }
      />
    </Page>
  )
}

export function LocalStart({ workspace }: { workspace: LocalWorkspaceState }) {
  const { api, harnesses, settings, folder, report } = workspace
  const [chosen, setChosen] = useState<ModelChoice | null>(null)
  const groups = useMemo(() => modelGroups(harnesses), [harnesses])
  const known = harnesses?.some(({ id }) => id === chosen?.harness) === true
  const target = known ? chosen : usualTarget(harnesses ?? [], settings)
  const start = useLocalStart({ api, target, onStarted: workspace.started, report })
  const { choice, sendWith } = useResearchChoice(true)
  const suggested = ({ text, research = false }: Suggestion) => {
    if (research) choice?.choose('standard')
    start.setDraft(text)
    document.getElementById(COMPOSER_AREA_ID)?.focus()
  }
  if (harnesses === null && workspace.failed)
    return <HostUnreachable onRetry={() => void workspace.refresh()} />
  if (harnesses?.length === 0) return <FirstHarness workspace={workspace} />
  const openOther = api?.openOtherFolder
  return (
    <ConversationFrame
      label={STRINGS.frame.newSession}
      title={STRINGS.frame.newSession}
      intro={
        <Greeting
          title={
            folder === null
              ? STRINGS.home.greeting
              : STRINGS.home.greetingInFolder(folderName(folder))
          }
        />
      }
      below={
        start.draft === '' &&
        choice?.depth === null && (
          <Suggestions suggestions={STRINGS.home.folderSuggestions} onChoose={suggested} />
        )
      }
      footer={
        <Composer
          draft={start.draft}
          setDraft={start.setDraft}
          onSend={(text) => sendWith((research) => start.send(text, research))}
          research={choice}
          sending={start.sending}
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
              disabled={harnesses === null || start.sending}
              onChoose={async (choice) => {
                setChosen(choice)
                return true
              }}
            />
          }
        />
      }
    />
  )
}
