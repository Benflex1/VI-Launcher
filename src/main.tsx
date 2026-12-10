import { createRoot } from 'react-dom/client'
import { App } from './app'
import '@fontsource-variable/inter'
import '@fontsource-variable/archivo/wdth.css'
import '@fontsource/yellowtail'
import './index.css'

createRoot(document.getElementById('root')!).render(<App />)
