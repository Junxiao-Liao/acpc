export const folderName = (folder: string): string =>
  folder.split(/[\\/]/).filter(Boolean).at(-1) ?? folder
