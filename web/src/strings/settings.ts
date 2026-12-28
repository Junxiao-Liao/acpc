export const SETTINGS_STRINGS = {
  title: 'Settings',
  sections: {
    general: 'General',
    harnesses: 'Harnesses',
    tiers: 'Tiers',
    models: 'Models',
    remote: 'Remote control',
    account: 'Account',
    people: 'People',
    server: 'Server',
    log: 'Log',
    'my-models': 'My models',
    'shared-models': 'Shared models',
  },
  saving: 'Saving',
  saved: 'Saved',
  notifications: {
    title: 'Notifications',
    detail: 'When something waits for you',
    unavailable: 'Not available in this browser',
  },
  theme: {
    theme: 'Appearance',
    auto: 'System',
    light: 'Light',
    dark: 'Dark',
  },
  approvals: 'Approvals',
  signedIn: 'Signed in',
  approvalModes: {
    manual: {
      name: 'Manual',
      description: 'Ask before every tool',
    },
    allow_edits: {
      name: 'Allow edits',
      description: 'Edit files, ask for commands',
    },
    auto: {
      name: 'Auto',
      description: 'Ask only when it is unclear',
    },
    bypass: {
      name: 'Bypass',
      description: 'Never ask',
    },
  },
} as const
