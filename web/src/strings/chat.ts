import { pluralize } from './common'

export const CHAT_STRINGS = {
  crew: {
    label: 'Worker crew',
    title: 'Crew',
    activeSummary: (active: number, attention: number) =>
      `${active} active${attention > 0 ? ` · ${attention} need${attention === 1 ? 's' : ''} attention` : ''}`,
    tierLabel: (tier: string) =>
      tier === 'middle'
        ? 'Middle'
        : tier === 'worker'
          ? 'Worker'
          : tier.charAt(0).toUpperCase() + tier.slice(1),
  },
  details: {
    conversationDetails: 'Conversation details',
    workersAndUsage: 'Workers and usage',
    noWorkerActivity: 'No worker activity yet.',
    statusSummary: (status: string, summary: string) => ` [${status}] ${summary}`,
    effortSuffix: (effort: string) => ` · ${effort}`,
  },
  markdown: {
    copy: 'Copy',
    copied: 'Copied',
  },
  transcript: {
    label: 'Transcript',
    empty: 'No notes yet. Start the conversation below.',
    previewLabel: (label: string) => `Preview ${label}`,
    you: 'You',
    agent: 'Agent',
    hiddenWorkers: (count: number) => `${count} more ${pluralize(count, 'worker')}`,
    collapsedTools: (count: number, researchOnly: boolean) =>
      `${count} completed ${researchOnly ? 'read/search/thought step' : 'tool'}${count === 1 ? '' : 's'}`,
  },
  workerInspector: {
    ariaLabel: (title: string) => `Worker inspector ${title}`,
    closeAriaLabel: 'Close worker inspector',
    backToParent: (parentTitle: string | undefined) =>
      `← Back to parent${parentTitle === undefined ? '' : ` · ${parentTitle}`}`,
    stopReason: (reason: string) => ` · ${reason}`,
    configuration: 'Configuration',
    workingDirectory: 'Working directory',
    usage: 'Usage',
    task: 'Task',
    timeline: 'Timeline',
    liveActivity: 'Live activity',
    report: 'Report',
    noDetailsRecorded: 'No details recorded.',
    noDispatchedTask: 'No dispatched task recorded.',
    noWorkerMessages: 'No worker messages recorded.',
    noStreamedActivity: 'No streamed worker activity recorded.',
    noReportYet: 'No report yet.',
    dispatched: '→ Dispatched',
    reported: '← Reported',
    statusLabel: (status: string) =>
      status === 'done' ? 'Done' : status.charAt(0).toUpperCase() + status.slice(1),
    tierLabel: (tier: string) =>
      tier === 'middle'
        ? 'Middle'
        : tier === 'worker'
          ? 'Worker'
          : tier.charAt(0).toUpperCase() + tier.slice(1),
  },
  workers: {
    approvalRequired: 'approval required',
    defaultActivityTitle: 'Activity',
    toolCall: 'Tool call',
    thinking: 'Thinking',
    output: 'Output',
    plan: 'Plan',
    actor: (harness: string, model: string) => `${harness}/${model}`,
    awaitsSlot: (agents: string, max: number) => `waits for a free slot: ${agents}, ${max} at once`,
    statusContent: (status: string, content: string) => `${status}: ${content}`,
    permissionTier: (tier: string) =>
      tier === 'middle' ? 'Middle' : tier === 'worker' ? 'Worker' : '',
    permissionOriginSuffix: (part: string) => ` · ${part}`,
    permissionTierPrefix: (tier: string) => `${tier} ·`,
  },
  composer: {
    writeMessage: 'Write a message',
    message: 'Message',
    send: 'Send',
    commandsLabel: 'Commands',
    harnessCommandsLabel: (harness: string) => `${harness} commands`,
    filesLabel: 'Files',
    loadingFiles: 'Loading files…',
    noFiles: 'No matching files.',
    slashHint: '↑↓ move · Tab complete · Enter select · Esc close',
    fileHint: '↑↓ move · Tab/Enter insert · Esc close',
    takesNoArgs: (command: string) => `${command} does not take arguments`,
    builtinDescriptions: {
      connect: 'Connect this session',
      tiers: 'Choose model and effort',
      bridge: 'Configure remote bridge',
    },
  },
  decisions: {
    pendingDecisions: 'Pending decisions',
    needsReview: (current: number, total: number) => `Needs review ${current} of ${total}`,
    noLongerPending: 'That request is no longer pending',
    mayHaveResolved: 'It may have expired or been resolved elsewhere.',
    showOtherPending: 'Show other pending requests',
    next: 'Next',
    scope: (scope: string) => ` · ${scope}`,
  },
  permission: {
    permissionRequest: 'Permission request',
    approveOnce: 'Approve once',
    deny: 'Deny',
    alwaysThisSession: 'Always this session',
    cancelRequest: 'Cancel request',
  },
  forms: {
    typedFormInput: 'Typed form input',
    yes: 'Yes',
    no: 'No',
    requiredSuffix: ' (required)',
    reloadForm: 'Reload form',
    waitingConfirmation: 'Waiting for confirmation.',
    loading: 'Loading form.',
    submitAnswers: 'Submit answers',
    declineForm: 'Decline form',
    cancelForm: 'Cancel form',
    selectOption: 'Select an option',
    emptyChoice: '(empty)',
    credentialWarning: 'Do not enter credentials or secrets.',
    loadFailed: 'Could not load this form.',
    unavailable: 'This form is no longer available.',
    unavailableOrResolved: 'This form is no longer available or was resolved elsewhere.',
    checkFields: 'Check the form fields and try again.',
    submitFailed: 'Could not submit the form.',
    submitAnswerFailed: 'Could not submit the form answer.',
    choiceDescription: (description: string) => ` — ${description}`,
  },
  turnControls: {
    ariaLabel: 'Secret Chat turns',
    stopRequested: 'Stop requested',
    stopReply: 'Stop reply',
    stoppingReply: 'Stopping reply',
    replyInProgress: 'Reply in progress',
    queuedPrompts: (count: number) => `${count} ${count === 1 ? 'prompt' : 'prompts'} queued`,
    replyCancelled: 'Reply cancelled',
    previousReplyCancelled: 'Previous reply cancelled',
  },
  modelSearch: {
    chooseModelAndEffort: 'Choose model and effort',
    searchModels: 'Search models',
    filterPlaceholder: 'Filter available models by name or ID...',
    thoughtEffort: 'Thought effort',
    effort: 'Effort',
    loadingModels: 'Loading models...',
    noMatchingModels: 'No matching models.',
    matchingModels: 'Matching models',
    triggerLabel: (model: string | undefined, effort: string | undefined) =>
      `Model: ${model ?? 'default'}${effort !== undefined ? ` · ${effort}` : ''}`,
  },
  history: {
    loadOlder: 'Load older history',
    loadingOlder: 'Loading older history...',
    jumpToLatest: 'Jump to latest',
    returnToLatest: 'Return to latest',
  },
  conversation: {
    conversation: 'Conversation',
    savedOnHost: 'Saved on host',
    secretMemoryOnly: 'Secret · memory only',
    memoryOnly: 'Memory only',
    detachWork: 'Detach work',
    detachNotice: 'Detaching closes this live view; the local session continues on this device.',
    closeHostedWorkNotice: 'Closing hosted work stops its hosted session.',
    liveWork: 'Live work',
    remoteLocalWork: 'Remote local work',
    hostedWork: 'Hosted work',
    localWork: 'Local work',
    secretChat: 'Secret chat',
    work: 'Work',
    localOnThisDevice: 'Local on this device',
    needsAttention: (count: number) => `Needs attention ${count}`,
    modeLabel: (name: string) => `Mode: ${name}`,
    memoryOnlyExpiry: (time: string) => `Memory only · expires ${time}`,
    closeSecretChat: 'Close Secret Chat',
    closeSecretNotice: 'Closing discards the memory-only Secret session.',
    targetHarness: 'Target harness',
    targetHarnessPlaceholder: 'e.g. lh or codex',
    earlierHistoryUnavailable: 'Earlier history unavailable.',
    unsavedReplyPreview: 'Unsaved reply preview',
    unsavedPrefix: 'Unsaved ·',
    attemptStatus: (status: string) =>
      status === 'starting'
        ? 'Starting'
        : status === 'compacting'
          ? 'Compacting'
          : status === 'saving'
            ? 'Saving'
            : status === 'failed'
              ? 'Failed'
              : status === 'unknown'
                ? 'Unknown outcome'
                : 'Generating',
    switchedHarness: (harness: string) => `Switched harness to ${harness}.`,
    savedTargetSwitched: (harness: string, model: string) =>
      `Saved chat target switched to ${harness} / ${model}.`,
    modelSwitched: (model: string) => `Model switched to ${model}.`,
    effortSwitched: (effort: string) => `Effort switched to ${effort}.`,
    executionModeSwitched: (mode: string) => `Execution mode switched to ${mode}.`,
    secretChatClosed: 'Secret chat closed.',
    reconnecting: 'Reconnecting',
    conversationUnavailable: 'Conversation unavailable.',
    historyStoppedAdvancing: 'Conversation history stopped advancing.',
  },
  artifacts: {
    languages: {
      html: 'HTML',
      svg: 'SVG',
      javascript: 'JavaScript',
      typescript: 'TypeScript',
      mermaid: 'Mermaid',
      csv: 'CSV table',
      json: 'JSON',
      markdown: 'Markdown',
      code: 'Code',
    },
    languageCode: (language: string) => `${language} code`,
    label: (languageLabel: string, ordinal: number) => `${languageLabel} ${ordinal}`,
    previewTitle: 'Artifact preview',
    closePreview: 'Close preview',
    svgUnavailableHtml: '<p>SVG preview unavailable.</p>',
    previewUnavailableHtml: '<p>Preview unavailable.</p>',
    emptyCsvHtml: '<p>Empty CSV.</p>',
    mermaidDiagramTitle: 'Mermaid diagram',
    mermaidSequenceDiagramTitle: 'Mermaid sequence diagram',
    arraySummary: (count: number) => `Array (${count})`,
    objectSummary: (count: number) => `Object (${count})`,
    labeledSummary: (label: string, count: number) => `${label} (${count})`,
  },
  usage: {
    sessionUsage: 'Session usage',
    usageByTier: 'Usage by tier',
    workerFallback: 'Worker',
    tool: 'Tool',
    tierLabel: (tier: string) =>
      tier === 'lead' ? 'Lead' : tier === 'middle' ? 'Middle' : tier === 'worker' ? 'Worker' : tier,
    workerScopeLabel: (tier: string, workerName: string) => `${tier} · ${workerName}`,
  },
} as const
