import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'

import App from './App'
import { applyStoredTheme } from './features/appearance/theme'
import { InterfaceProvider } from './interface/InterfaceProvider'
import './style.css'

applyStoredTheme()

createRoot(document.getElementById('root') as HTMLElement).render(
  <StrictMode>
    <InterfaceProvider>
      <App />
    </InterfaceProvider>
  </StrictMode>,
)
