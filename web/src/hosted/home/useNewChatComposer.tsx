import { useMemo, useState } from 'react'

import { ModelMenu } from '../../features/models/ModelMenu'
import type { ModelChoice } from '../../features/models/modelChoices'
import { targetGroups } from '../controls/targetGroups'
import { useCloudTargets } from '../controls/useCloudTargets'
import type { Conversation, Project } from '../types'
import { useNewChat } from './useNewChat'

export function useNewChatComposer({
  identity,
  draftName,
  project,
  title,
  onCreated,
}: {
  identity: string
  draftName: string
  project: Project | null
  title: string | null
  onCreated: (chat: Conversation) => void
}) {
  const [target, setTarget] = useState<ModelChoice | null>(null)
  const { targets, problem } = useCloudTargets()
  const groups = useMemo(() => targetGroups(targets), [targets])
  const chat = useNewChat({
    identity,
    draftName,
    projectId: project?.id ?? null,
    target,
    title,
    onCreated,
  })
  const usual = {
    harness: project?.default_harness ?? targets?.harness,
    model: project?.default_model ?? targets?.model,
  }
  const modelMenu = (
    <ModelMenu
      source={{ kind: 'known', groups: problem === undefined ? groups : [] }}
      current={target === null ? usual : { harness: target.harness, model: target.id }}
      problem={problem}
      onChoose={async (choice) => {
        setTarget(choice)
        return true
      }}
    />
  )
  return { chat, modelMenu }
}
