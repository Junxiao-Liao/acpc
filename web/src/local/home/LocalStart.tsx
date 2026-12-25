import { Bot } from 'lucide-react'
import { useMemo, useState } from 'react'

import { ConversationFrame } from '../../features/conversation/ConversationFrame'
import { COMPOSER_AREA_ID, Composer } from '../../features/conversation/composer/Composer'
import { useResearchChoice } from '../../features/conversation/research/useResearchChoice'
import { Page } from '../../features/frame/Page'
import { Greeting } from '../../features/home/Greeting'
import { type Suggestion, Suggestions } from '../../features/home/Suggestions'
import { ModelMenu } from '../../features/models/ModelMenu'
import type { ModelChoice } from '../../features/models/modelChoices'
import { folderName } from '../../features/navigation/folderName'
import { routeAddress } from '../../features/navigation/routes'
import { Button } from '../../interface/actions/Button'
import { LinkButton } from '../../interface/actions/LinkButton'
import { EmptyState } from '../../interface/feedback/EmptyState'
import { STRINGS } from '../../strings'
import type { LocalWorkspaceState } from '../workspace/useLocalWorkspace'
import { FolderMenu } from './FolderMenu'
import { harnessGroups, usualTarget } from './startTargets'
import { useLocalStart } from './useLocalStart'

function StartProblem({ workspace }: { workspace: LocalWorkspaceState }) {
  return (
    <Page title={STRINGS.frame.newSession}>
      {workspace.failed ? (
        <EmptyState
          title={STRINGS.works.localWorkspace.unreachable}
          action={
            <Button variant="primary" onClick={() => void workspace.refresh()}>
              {STRINGS.common.actions.retry}
            </Button>
          }
        />
      ) : (
        <EmptyState
          icon={Bot}
          title={STRINGS.home.noHarness}
          text={STRINGS.home.noHarnessText}
          action={
            <LinkButton
              variant="primary"
              href={routeAddress({ page: 'settings', section: 'harnesses' })}
            >
              {STRINGS.home.addHarness}
            </LinkButton>
          }
        />
      )}
    </Page>
  )
}

export function LocalStart({ workspace }: { workspace: LocalWorkspaceState }) {
  const { api, harnesses, settings, folder, report } = workspace
  const [chosen, setChosen] = useState<ModelChoice | null>(null)
  const groups = useMemo(() => harnessGroups(harnesses), [harnesses])
  const known = harnesses?.some(({ id }) => id === chosen?.harness) === true
  const target = known ? chosen : usualTarget(harnesses ?? [], settings)
  const start = useLocalStart({ api, target, onStarted: workspace.started, report })
  const { choice, sendWith } = useResearchChoice(true)
  const suggested = ({ text, research = false }: Suggestion) => {
    if (research) choice?.choose('standard')
    start.setDraft(text)
    document.getElementById(COMPOSER_AREA_ID)?.focus()
  }
  if (harnesses === null ? workspace.failed : harnesses.length === 0)
    return <StartProblem workspace={workspace} />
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
              current={{ harness: target?.harness, model: target?.id, name: target?.name }}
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
