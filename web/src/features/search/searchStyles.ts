import { classNames } from '../../interface/classNames'
import { POPUP_SURFACE } from '../../interface/overlays/popupStyles'

export const SEARCH_SURFACE = classNames(
  POPUP_SURFACE,
  'fixed inset-x-3 top-3 z-40 mx-auto flex max-h-[min(34rem,calc(100dvh-1.5rem))] max-w-160 flex-col overflow-hidden md:top-[12vh]',
)

export const SEARCH_LINE = 'flex items-center gap-3 border-b border-border px-4'

export const SEARCH_INPUT =
  'h-13 min-w-0 flex-1 bg-transparent text-[0.9375rem] outline-none touch:text-[1rem]'
