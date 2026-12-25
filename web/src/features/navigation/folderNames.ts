const HOME = /^(?:\/home\/[^/]+|\/Users\/[^/]+|\/root|[A-Za-z]:\\Users\\[^\\]+)(?=[\\/]|$)/

export const folderName = (folder: string): string =>
  folder.split(/[\\/]/).filter(Boolean).at(-1) ?? folder

export const homePath = (folder: string): string => folder.replace(HOME, '~')

export function shortFolders(folders: readonly string[]): (folder: string) => string {
  const places = new Map<string, Set<string>>()
  for (const folder of folders) {
    const name = folderName(folder)
    places.set(name, (places.get(name) ?? new Set()).add(folder))
  }
  return (folder) => {
    const name = folderName(folder)
    return (places.get(name)?.size ?? 0) > 1 ? homePath(folder) : name
  }
}
