export const LAUNCHER_STRINGS = {
  title: 'Where should we work?',
  openFolder: 'Open folder',
  connect: 'Connect to a server',
  recent: 'Recent',
  forget: (name: string) => `Remove ${name} from this list`,
  address: 'Server address',
  addressExample: 'acpc.example.com',
  connectButton: 'Connect',
  sharedData: 'Data shared with the terminal',
  dataIn: (name: string) => `Data in ${name}`,
  ownData: 'Choose a data folder',
  failed: 'This did not open.',
} as const
