import { createRoot } from 'react-dom/client'
import { loadLanguage } from './lib/language'
import '@fontsource-variable/archivo/wdth.css'
import './index.css'

// The pages make their texts as soon as they are read, so the language comes first.
void loadLanguage().then(() => import('./app')).then(({ App }) =>
  createRoot(document.getElementById('root')!).render(<App />))
