export function FolderDetail({ folder }: { folder: string | undefined }) {
  if (folder === undefined || folder === '') return null
  return (
    <span className="min-w-0 truncate text-meta text-text-tertiary max-md:hidden">{folder}</span>
  )
}
