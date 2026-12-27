export const ADMINISTRATION_STRINGS = {
  people: {
    email: 'Email address',
    emailPlaceholder: 'friend@example.com',
    add: 'Add',
    admin: 'Admin',
    remove: (email: string) => `Remove ${email}`,
    removeTitle: (email: string) => `Remove ${email}?`,
    removeText: 'They are signed out at once. Their chats stay on the server.',
    removeButton: 'Remove',
    notLoaded: 'Could not load the people.',
    notAdded: 'Could not add this person.',
    notRemoved: 'Could not remove this person.',
  },
} as const
