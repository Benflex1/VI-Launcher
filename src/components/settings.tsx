import { useEffect, useRef, useState } from 'react'
import { FolderPlus, X } from 'lucide-react'
import { api, type Protons, type Setup } from '@/lib/api'
import { describeFolder } from '@/lib/folders'
import { pickPath } from '@/lib/picker'
import { Button } from './ui/button'
import { Select } from './ui/menu'
import { More, Notice, Page, Row, Section, State, Toggle, type Run } from './shared'
import { chooseLanguage, chosenLanguage, languages, nameOf, said, t } from '@/lib/language'

/** Where Settings leads. */
export type SettingsTarget = 'Updates'

export function SettingsPage({ setup, pending, playing = false, atSystem = false, run, refresh, open }: {
  setup: Setup
  pending: boolean
  playing?: boolean
  /** The user came for the checks of this computer. */
  atSystem?: boolean
  run: Run
  refresh: () => Promise<void>
  open: (page: SettingsTarget) => void
}) {
  const [problem, setProblem] = useState('')
  const [protons, setProtons] = useState<Protons | null>(null)
  const system = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!setup.mock) void api.protons().then(setProtons).catch(() => undefined)
  }, [setup])
  useEffect(() => { if (atSystem) system.current?.scrollIntoView?.({ block: 'start' }) }, [atSystem, protons])
  const roots = setup.runtimeRoots
  const game = setup.gameDirectory

  const save = (action: () => Promise<unknown>, label?: string) => void run(async () => {
    await action()
    await refresh()
  }, label)
  /** Folder changes are saved at once, like every other setting. */
  const saveFolders = (nextRoots: string[], nextGame: string, label: string) =>
    save(() => api.saveHostSettings(nextRoots, nextGame || null), label)
  const later = playing ? t('Saved. Applies from the next session.') : undefined

  /** Picks a folder, checks it, and returns it only when it can be used. */
  const choose = async (kind: 'runtime' | 'game', current: string, title: string) => {
    setProblem('')
    const chosen = await pickPath({ kind: 'directory', current, title })
    if (!chosen) return null
    const check = await api.validateDirectory(chosen, kind)
    if (!check.valid) {
      setProblem(describeFolder(check, '').message)
      return null
    }
    return chosen
  }

  const changeGame = async () => {
    const chosen = await choose('game', game, t('Choose the folder with your game files'))
    if (chosen) saveFolders(roots, chosen, t('Game folder changed'))
  }
  const addRoot = async () => {
    const chosen = await choose('runtime', roots[0] ?? '', t('Add a folder that contains runtimes'))
    if (chosen && !roots.includes(chosen)) saveFolders([...roots, chosen], game, t('Folder added'))
  }

  return <Page title={t('Settings')}>
    <Section label={t('Launcher')}>
      <div className="rows"><Row title={t('Updates')} description={t('New versions of Pierhead, your runtimes and your mods, and how often to look for them.')}>
        <Button variant="secondary" onClick={() => open('Updates')}>{t('Open updates')}</Button>
      </Row>
      {languages.length > 1 && <Row title={t('Language')} description={t('What is not translated yet is in English.')}>
        <Select label={t('Language')} value={chosenLanguage() ?? ''} disabled={pending} onChange={code => chooseLanguage(code || null)} options={[
          { value: '', label: t('As your system') },
          ...languages.map(code => ({ value: code, label: nameOf(code) })),
        ]} />
      </Row>}
      <Switch label={t('Full screen')} value={setup.fullScreen} disabled={pending}
        description={t("With larger text, for a handheld or a TV. It is on by itself in Steam's gaming mode.")}
        change={value => save(() => api.setFullScreen(value))} /></div>
    </Section>

    <Section title={t('Folders')}>
      {problem && <Notice error>{problem}</Notice>}
      <div className="rows">
        <Row title={t('Game folder')} description={game || t('Not chosen yet')}>
          <Button variant="secondary" disabled={pending} onClick={() => void changeGame()}>{t('Change…')}</Button>
        </Row>
        <Row title={t('Runtime folders')} description={[t('Extra places to look for runtimes. The ones next to your game, installed or imported are always found.'), roots.length === 0 && t('No extra runtime folders.')].filter(Boolean).join(' ')}>
          <Button variant="secondary" aria-label={t('Add runtime folder')} disabled={pending} onClick={() => void addRoot()}><FolderPlus /> {t('Add…')}</Button>
        </Row>
        {roots.length > 0 && <ul className="files" aria-label={t('Runtime folders')}>
          {roots.map(root => <li key={root}>
            <span className="mono">{root}</span>
            <Button size="sm" variant="quiet" aria-label={t('Remove {name}', { name: root })} title={t('Stops looking here. No files are deleted.')} disabled={pending}
              onClick={() => saveFolders(roots.filter(item => item !== root), game, t('Folder removed'))}><X /> {t('Remove')}</Button>
          </li>)}
        </ul>}
      </div>
    </Section>

    {!setup.mock && <Section title={t('While you play')}>
      <div className="rows">
        <Switch label={t('Keep the screen awake')} value={setup.keepAwake} disabled={pending || !setup.keepAwakeAvailable}
          description={setup.keepAwakeAvailable ? t('The screen neither locks nor turns off during a session.') : t('It needs kde-inhibit or systemd-inhibit, which is not installed.')}
          change={value => save(() => api.sessionOptions(value, setup.performanceProfile), later)} />
        <Switch label={t('Use the performance power profile')} value={setup.performanceProfile} disabled={pending || !setup.performanceAvailable}
          description={setup.performanceAvailable ? t('The power profile you had comes back after the session.') : t('It needs power-profiles-daemon, which is not installed.')}
          change={value => save(() => api.sessionOptions(setup.keepAwake, value), later)} />
        {protons && protons.found.length > 0 && <Row title="Proton" description={t("For the Windows runtimes Pierhead installed. Automatic lets each runtime take the one on this computer that suits it, or Pierhead's own. Applies from the next session.")}>
          <Select label="Proton" value={protons.chosen ?? ''} disabled={pending} onChange={path => save(() => api.setProton(path || null), t('Proton changed'))} options={[
            { value: '', label: t('Automatic') },
            ...protons.found.map(({ path, name }) => ({ value: path, label: name, note: path })),
            ...protons.chosen && !protons.found.some(proton => proton.path === protons.chosen)
              ? [{ value: protons.chosen, label: t('{name} (missing)', { name: protons.chosen.split('/').pop() }), note: t('Automatic is used instead.') }] : [],
          ]} />
        </Row>}
      </div>
    </Section>}

    <div ref={system}><Section title={t('This computer')}>
      {setup.mock ? <p className="text">{t('Test mode does not look at this computer.')}</p> : <>
        <div className="rows" role="group" aria-label={t('Host capabilities')}>
          <Row title={t('Graphics card')} description={setup.gpuName ?? t('Not recognised')} />
          {setup.health.map(cap => <Row key={cap.id} title={said(cap.label)}
            description={cap.available || !cap.hint ? cap.detail : `${said(cap.detail)}. ${said(cap.hint)}`}>
            <State tone={cap.available ? 'good' : 'warn'}>{cap.available ? t('Available') : t('Missing')}</State>
          </Row>)}
        </div>
        <p className="text">{t('Something that is missing here never blocks Play, unless the runtime you use needs it. Play says so then.')}</p>
      </>}
    </Section></div>

    <Section label={t('Advanced')}><More summary={t('Advanced')}>
      <div className="rows"><Switch label={t('Launcher memory watchdog')} value={setup.watchdogEnabled} disabled={pending}
        description={t('Watches the available memory with runtimes that support it, and asks the game to stop when it stays critical. Turn it off to leave that to the runtime. Applies from the next session.')}
        change={value => save(() => api.setWatchdog(value), value ? t('Watchdog enabled') : t('Watchdog disabled'))} /></div>
      <p className="text">{t('To require a systemd scope or Bubblewrap for every launch, set "execution" in host.json.')}</p>
    </More></Section>
  </Page>
}

function Switch({ label, description, value, disabled, change }: {
  label: string; description: string; value: boolean; disabled: boolean; change: (value: boolean) => void
}) {
  return <Row title={label} description={description}>
    <Toggle aria-label={label} checked={value} disabled={disabled} onChange={event => change(event.target.checked)}>{value ? t('On') : t('Off')}</Toggle>
  </Row>
}
