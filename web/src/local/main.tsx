import { createRoot } from 'react-dom/client'

import '../style.css'
import { LocalWorkspace } from './LocalWorkspace'
import { applyStoredTheme } from '../features/appearance/theme'

applyStoredTheme()

createRoot(document.getElementById('root') as HTMLElement).render(<LocalWorkspace />)
