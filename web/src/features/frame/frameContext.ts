import { createContext, useContext } from 'react'

type Frame = {
  phone: boolean
  openNavigation: () => void
  setPanelOpen: (open: boolean) => void
}

export const FrameContext = createContext<Frame>({
  phone: false,
  openNavigation: () => {},
  setPanelOpen: () => {},
})

export const useFrame = () => useContext(FrameContext)
