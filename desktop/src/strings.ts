export const STRINGS = {
  launcher: {
    openFolder: 'Open Folder',
    folderGone: 'This folder was not found.',
  },
  menu: {
    about: 'About acpc',
    file: 'File',
    newSession: 'New Session',
    openFolder: 'Open Folder',
    openRecent: 'Open Recent',
    connect: 'Connect to a Server',
    settings: 'Settings',
    view: 'View',
    search: 'Search',
    sidebar: 'Show or Hide Sidebar',
    homepage: 'acpc on GitHub',
  },
  serverWindow: {
    invalidAddress: 'Enter a web address such as acpc.example.com.',
    openFailed: 'The server did not open. Check its web address and certificate.',
  },
  localMode: {
    openFailed: 'This folder did not open.',
    forbidden: 'This window may not do that.',
    invalidRequest: 'acpc did not understand this request.',
    localHostUnreachable: 'acpc did not answer.',
    invalidSession: 'This session does not exist.',
  },
  sidecar: {
    startupAborted: 'host startup aborted',
    unexpectedStartupOutput: 'unexpected host startup output',
  },
  bridge: {
    signInFirst: 'Sign in to the server first.',
    wrongNameOrPassword: 'The name or the password is wrong.',
    tryAgainIn: (seconds: number) => `Too many tries. Try again in ${seconds} s.`,
    problems: {
      connecting: 'The server did not answer.',
      reconnecting: 'The server did not answer.',
      unreachable: 'The server did not answer. Check its web address.',
      refused: 'The server does not accept this sign-in.',
      not_accepted: 'The server did not accept this session.',
      ended: 'Remote control was stopped.',
    },
    notAcceptedBecause: (reason: string) => `The server did not accept this session: ${reason}`,
    restLeftOut: '[The rest is only on the computer that runs this session.]',
    answerTooLarge: 'the answer is too large to send',
    requestFailed: 'acpc did not answer.',
    unknownCommand: 'this acpc does not know the command; update it',
  },
  build: {
    hostRequired:
      'build the host first: cargo build --locked -p acpc-host-server --no-default-features',
    localUiRequired: 'build the local UI first: cd web && npm run build:desktop',
    releaseHostRequired: (binary: string) =>
      `build the release host first: cargo build --locked --release -p acpc-host-server --no-default-features (missing ${binary})`,
    packagedResourcesRequired: 'packaged resources path is unavailable',
  },
}
