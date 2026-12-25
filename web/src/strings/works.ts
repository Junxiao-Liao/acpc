export const WORK_STRINGS = {
  sidebar: {
    signOut: 'Sign out',
  },
  hostedWorkspace: {
    liveWorkStatusStale: 'Could not refresh the sessions.',
    featureUnavailable: 'This server does not offer that.',
    pushAlertsDisabled: 'Notifications are off',
    pushAlertsEnabled: 'Notifications are on',
    notificationPermissionDenied: 'This browser does not allow notifications from acpc.',
    requestNoLongerPending: 'This was answered already or has expired.',
    secretRequestExpired: 'This temporary chat has ended.',
    savedChat: 'Chat',
    sessionUnreachable: 'That session cannot be reached any more.',
  },
  newChat: {
    rename: 'Rename',
    defaultTitle: 'New chat',
    titleLabel: 'Title',
    firstTurnFailed: 'The reply failed before it was saved. Your message is still here.',
    firstSendUnknown:
      'It is not known whether your message was saved. Look at the chat in the sidebar before you send it again.',
    firstSendUncertain:
      'It is not certain that your message was saved. Look at the chat in the sidebar before you send it again.',
    firstMessageTooLarge: 'This message is too long for the model.',
    firstReplySaving: 'The reply is being saved already. Look at the chat in the sidebar.',
    creationOutcomeUncertain:
      'The server did not answer. Look whether the chat is in the sidebar before you send again.',
  },
  localWorkspace: {
    unavailable: 'This page only works in the acpc app.',
    unreachable: 'acpc does not answer',
    thisComputer: 'This computer',
    untitled: 'New session',
    requestNoLongerPending: 'This was answered already.',
  },
  localConversation: {
    approvalNotificationTitle: 'acpc needs an approval',
    formNotificationTitle: 'acpc has a question',
    notificationBody: 'Open acpc to answer.',
    resumingBeforeSend: 'Continuing the session',
    switchingHarness: (harness: string) => `Changing to ${harness}`,
    switchedHarness: (harness: string) => `Now with ${harness}`,
    switchHarness: 'Change harness',
    switch: 'Change',
    resume: 'Continue session',
    stopSession: 'Stop session',
    remoteControl: 'Remote control',
    remoteControlOn: 'Remote control on',
    stopRemoteControl: 'Stop remote control',
    connect: 'Connect',
    serverAddress: 'Server address',
    serverAddressPlaceholder: 'https://acpc.example.com',
    accessToken: 'Access token',
    reconnecting: 'acpc does not answer. Trying again.',
  },
  localStart: {
    firstMessageRejected: 'The first message was not accepted. It is still in the composer.',
    firstMessageUncertain:
      'It is not certain that the first message arrived. Look at the session before you send it again.',
  },
  controls: {
    resumeToSearchModels: 'Continue the session to choose a model.',
    modelChanged: (model: string) => `Model changed to ${model}.`,
    effortChanged: (effort: string) => `Effort changed to ${effort}.`,
    modeChanged: (mode: string) => `Mode changed to ${mode}.`,
  },
} as const
