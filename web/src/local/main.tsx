import { createRoot } from 'react-dom/client'

import '../style.css'
import { LocalWorkspace } from './LocalWorkspace'

createRoot(document.getElementById('root') as HTMLElement).render(<LocalWorkspace />)
