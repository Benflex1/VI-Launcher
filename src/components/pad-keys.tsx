import { Circle, Menu, Plus, X } from 'lucide-react'
import type { ReactNode } from 'react'
import type { Pad } from '@/lib/controller'
import { t } from '@/lib/language'

/** What the buttons are called on it, or the sign that is on them. */
const keys = (): Record<Pad, { accept: ReactNode; back: ReactNode; pages: [string, string]; play: ReactNode }> => ({
  xbox: { accept: 'A', back: 'B', pages: ['LB', 'RB'], play: <Menu aria-label={t('Menu')} /> },
  playstation: { accept: <X aria-label={t('Cross')} />, back: <Circle aria-label={t('Circle')} />, pages: ['L1', 'R1'], play: <Menu aria-label={t('Options')} /> },
  nintendo: { accept: 'A', back: 'B', pages: ['L', 'R'], play: <Plus aria-label={t('Plus')} /> },
})

/** What the buttons of the controller do, while one is used. `pages`: there are several. */
export function PadKeys({ pad, pages: several }: { pad: Pad; pages: boolean }) {
  const { accept, back, pages: [previous, next], play } = keys()[pad]
  return <ul className="pad-keys" aria-label={t('Controller buttons')}>
    <li><kbd>{accept}</kbd><p>{t('Select')}</p></li>
    <li><kbd>{back}</kbd><p>{t('Back')}</p></li>
    {several && <>
      <li><kbd className="wide">{previous}</kbd><kbd className="wide">{next}</kbd><p>{t('Pages')}</p></li>
      <li><kbd>{play}</kbd><p>{t('Play')}</p></li>
    </>}
  </ul>
}
