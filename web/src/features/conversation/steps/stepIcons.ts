import {
  FileInput,
  FilePen,
  FilePlus2,
  FileText,
  FileX2,
  Globe,
  type LucideIcon,
  Search,
  SquareTerminal,
  Wrench,
} from 'lucide-react'

import type { StepKind } from './callDetails'

export const STEP_ICONS: Record<StepKind, LucideIcon> = {
  read: FileText,
  search: Search,
  edit: FilePen,
  create: FilePlus2,
  delete: FileX2,
  move: FileInput,
  run: SquareTerminal,
  fetch: Globe,
  use: Wrench,
}
