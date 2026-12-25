import { createRoot } from 'react-dom/client'

import '../style.css'
import { applyStoredTheme } from '../features/appearance/theme'
import { InterfaceProvider } from '../interface/InterfaceProvider'
import { LocalWorkspace } from './LocalWorkspace'

applyStoredTheme()

createRoot(document.getElementById('root') as HTMLElement).render(
  <InterfaceProvider>
    <LocalWorkspace />
  </InterfaceProvider>,
)
