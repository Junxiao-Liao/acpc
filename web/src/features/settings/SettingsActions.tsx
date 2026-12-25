import { createContext, type ReactNode, useContext } from 'react'
import { createPortal } from 'react-dom'

export const SettingsActionsPlace = createContext<HTMLElement | null>(null)

export function SettingsActions({ children }: { children: ReactNode }) {
  const place = useContext(SettingsActionsPlace)
  return place === null ? null : createPortal(children, place)
}
