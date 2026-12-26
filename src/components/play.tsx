import { Boxes, CircleX, FolderOpen, Gauge, Play, RefreshCw, RotateCw, ShieldCheck, SlidersHorizontal, Sparkles, Square, TriangleAlert, Undo2, Wrench, X } from 'lucide-react'
import { clsx } from 'clsx'
import { useEffect, useState, type ComponentProps } from 'react'
import { api, type LatestSaves, type ModSuspects, type PlayState, type Preflight, type Runtime, type Session, type SessionKind, type Setup, type Status, type Settings } from '@/lib/api'
import { PresetState } from './graphics'
import { Button } from './ui/button'
import { Menu, Select } from './ui/menu'
import { InstallState, NeedsNote } from './needs'
import { Cover, duration, fixFor, formatDate, metric, Notice, SessionLogDialog, State, withVersion } from './shared'
import { fallbackNotice } from '@/lib/catalogue'
import { availablePresets, presetName, presetNote, quickControls, resolution, resolvePreset } from '@/lib/graphics'
import { modsApi, type ProfileView } from '@/lib/mods'
import { repeat } from '@/lib/repeat'
import { plural, rich, said, t } from '@/lib/language'

interface Props {
  setup: Setup
  runtime: Runtime | undefined
  settings: Settings | undefined
  status: Status
  /** What the page is about. Everything it offers follows from this. */
  play: PlayState
  pending: boolean
  /** The last pre-launch checks, once there are any. */
  preflight: Preflight | null
  /** More recent saves of another runtime, if there are any. */
  saves: LatestSaves | null
  onContinue: (saves: LatestSaves) => void
  onCompareSaves: (saves: LatestSaves) => void
  onDeclineSaves: (saves: LatestSaves) => void
  /** Stop or Cancel was pressed and is on its way. */
  ending: boolean
  onRuntime: (id: string) => void
  onSettings: (settings: Settings) => void
  /** Takes the last change of the settings back, if there is one. */
  onUndo?: () => void
  onPlay: (session: SessionKind) => void
  onAcceptAndPlay: (session: SessionKind) => void
  onDiagnosticPlay: (session: SessionKind) => void
  /** Takes the mod changes back that may have made the last session fail, and plays. */
  onTakeModsBack: () => void
  /** Returns to the version of the runtime before the present one, and plays. */
  onGoBack: (session: SessionKind) => void
  onStop: () => void
  onPrepare: () => void
  /** Opens the live numbers, or the report of this session. */
  onDiagnostics: (session?: string) => void
  onPlayWithMods: (enabled: boolean) => void
  /** Gets what the runtime needs. `command` is the one that was shown for packages. */
  onSetUp: (command: string | null) => void
  onCheckAgain: () => void
  onFindGame: () => void
  /** A shortcut asked for this runtime: Play is pressed as soon as it can be. */
  wanted: boolean
  onWanted: () => void
  open: (page: 'Graphics' | 'Runtimes' | 'Mods' | 'Saves' | 'Settings') => void
}

export const RECOVERED = t('Pierhead closed while this session was running and found it again when it started. Stop works as usual. Live numbers and the session log come back with your next session.')

/** Every headline of the page. qa/layout-check.mjs measures them all. */
export const headlines = {
  ready: t('Ready to play'), running: t('Session active'), benchmark: t('Benchmark running'), stopping: t('Stopping'),
  start: t('Starting'), setUp: t('Setting up'), shaders: t('Preparing shaders'), setupMissing: t('Not set up yet'),
  ended: t('Ended with an error'), notStarted: t('Could not start'), busy: t('Runtime busy'),
  accept: t('Runtime changed'), gameFolder: t('Game files missing'), runtimes: t('Runtime unavailable'), checkAgain: t('Not ready yet'),
}

function headline(play: PlayState, active: Session | null) {
  switch (play.state) {
    case 'running': return active?.kind === 'Benchmark' ? headlines.benchmark : headlines.running
    case 'preparing': return headlines[play.task]
    case 'failed': return play.session ? headlines.ended : headlines.notStarted
    case 'blocked': return headlines[play.fix ?? 'busy']
    default: return headlines[play.state]
  }
}

export function PlayPage({ setup, runtime, settings, status, play, preflight, saves, pending, ending, onContinue, onCompareSaves, onDeclineSaves, onRuntime, onSettings, onUndo, onPlay, onAcceptAndPlay, onDiagnosticPlay, onTakeModsBack, onGoBack, onStop, onPrepare, onDiagnostics, onPlayWithMods, onSetUp, onCheckAgain, onFindGame, wanted, onWanted, open }: Props) {
  const last = status.history.find(session => session.runtimeId === runtime?.id && ['Play', 'DiagnosticPlay', 'Record', 'Capture'].includes(session.kind))
  const active = status.active
  const [logOpen, setLogOpen] = useState(false)
  // A set-up does not keep the user from choosing another runtime.
  const under = play.state === 'running' || play.state === 'stopping' || (play.state === 'preparing' && play.task !== 'setUp')
  const mods = useMods(setup, runtime, under)
  const locked = pending || under
  // Which session Play starts is not known before the mods are.
  const undecidedMods = setup.playWithMods && mods.supported && !mods.known
  const undecided = pending || undecidedMods
  const canPlay = play.state === 'ready' || play.state === 'failed'
  // Backend errors name the page where they are fixed.
  const failedFix = play.state === 'failed' ? fixFor(play.reason) : undefined
  // With mods on, Play is modded whenever enabled mods can load. If they
  // cannot be prepared, the launch fails with the reason instead of starting
  // without them.
  const session: SessionKind = setup.playWithMods && mods.supported && mods.enabled > 0 ? 'modded' : 'vanilla'
  useEffect(() => {
    if (!wanted || undecided) return
    onWanted()
    // Otherwise the page says what is missing.
    if (canPlay) onPlay(session)
  }, [wanted, undecided])
  // A modded Play has its own saves. While something is under way, or before
  // there is a runtime to play, the saves can wait.
  const offered = !undecidedMods && session === 'vanilla'
    && (canPlay || play.state === 'setupMissing' || (play.state === 'blocked' && play.fix === 'accept'))
  const starts = runtime && settings && [
    session === 'modded' ? plural(mods.enabled, '{runtime} with {count} mod', '{runtime} with {count} mods', { runtime: withVersion(runtime.name, runtime.version) }) : withVersion(runtime.name, runtime.version),
    // It stays on one line.
    resolution(runtime, settings)?.replaceAll(' ', '\u00a0'),
  ].filter(Boolean).join(', ')
  const network = networkNotice(active ?? last, Boolean(active))
  const fallback = fallbackNotice(setup, runtime?.id)

  return <div className="stage">
    <div className="stage-main">
      <section aria-label={t('Session controls')}>
        <div aria-live="polite"><h1 className="headline">{headline(play, active)}</h1></div>
        {play.state === 'preparing' ? <div className="under-way">
          <InstallState progress={play} />
          {play.phase.startsWith('Preparing shaders') && <p>{t('Only the first time with a new version or graphics driver. Cancel keeps what is done.')}</p>}
        </div> : <p className="about">{active ? `${active.runtime}, ${duration(active.seconds)}` : starts}</p>}
        {play.state === 'running' && active?.kind === 'Benchmark' && <div className="under-way">
          <progress aria-label={t('Task progress')} max={active.progress?.total} value={active.progress?.completed} />
        </div>}
        <div className="launch">
          <MainAction play={play} pending={play.state === 'setupMissing' ? pending : undecided} ending={ending} onStop={onStop} onCheckAgain={onCheckAgain} onFindGame={onFindGame} open={open} onSetUp={onSetUp}
            onPlay={() => onPlay(session)} onAcceptAndPlay={() => onAcceptAndPlay(session)} />
          {canPlay && <Menu label={t('More ways to start')} variant="glass" className="more-ways" actions={[
            runtime?.shaderPreparation && { label: t('Prepare shaders'), icon: <Sparkles />, note: t('Takes a few minutes now, and the game stutters less later.'), disabled: pending, onSelect: onPrepare },
            runtime?.detailedTiming && { label: t('Diagnostic Play'), icon: <Gauge />, note: t('Plays as usual and records the time of every picture.'), disabled: undecided, onSelect: () => onDiagnosticPlay(session) },
          ]} />}
        </div>
      </section>
      {play.state === 'blocked' && play.fix !== 'accept' && <Notice error>{play.reason}</Notice>}
      {play.state === 'failed' && <Notice error>{said(play.reason)}
        {failedFix && <button type="button" className="link" onClick={() => open(failedFix.page)}>{failedFix.label}</button>}
        {play.session && last?.id === play.session && last.hasLog
          && <button type="button" className="link" onClick={() => setLogOpen(true)}>{t('View log')}</button>}
      </Notice>}
      {play.state === 'failed' && play.previous && runtime && <section className="question" aria-labelledby="unproven">
        <strong id="unproven">{t('{runtime} has not gone well yet', { runtime: withVersion(runtime.name, runtime.version) })}</strong>
        <p>{t('{previous}, the version before, is still on this computer. Saves and settings stay when you go back.', { previous: play.previous })}</p>
        <div className="actions"><Button size="sm" variant="secondary" disabled={pending} onClick={() => onGoBack(session)}><Undo2 /> {t('Go back to {previous} and retry', { previous: play.previous })}</Button></div>
      </section>}
      {play.state === 'failed' && play.mods && <Suspects mods={play.mods} disabled={pending} onTakeBack={onTakeModsBack} onWithout={() => onPlay('vanilla')} />}
      {play.state === 'setupMissing' && <div className="question" role="note" aria-label={t('What {runtime} needs', { runtime: runtime?.name })}>
        <strong>{t('{runtime} needs something more to start', { runtime: runtime?.name })}</strong><NeedsNote missing={play.missing} />
      </div>}
      {play.state === 'blocked' && play.fix === 'accept' && runtime?.hash && <Notice>
        {runtime.trust === 'official'
          ? rich('This {runtime} executable is not the reviewed build. Accept & Play trusts this exact file (SHA-256 {code}) for this installation and remembers it.', { runtime: runtime.name, code: <code>{runtime.hash.slice(0, 16)}…</code> })
          : rich('{runtime} changed since you trusted it. Make sure it is safe: Accept & Play trusts its files as they are now (executable SHA-256 {code}) and remembers it.', { runtime: runtime.name, code: <code>{runtime.hash.slice(0, 16)}…</code> })}
      </Notice>}
      {fallback && <Notice>{fallback}</Notice>}
      {active?.recovered && <Notice>{RECOVERED}</Notice>}
      {(active?.explanation ?? active?.metrics.pressure) && <Notice error>{active?.explanation ?? active?.metrics.pressure}</Notice>}
      {network && <Notice>{network}</Notice>}
      {runtime && canPlay && preflight && <PreflightChecks preflight={preflight} />}
    </div>
    <div className="stage-side">
      {runtime && saves && offered && <section className="glass" aria-label={t('Your latest saves')}>
        <strong>{t('Your latest saves are in {runtime}', { runtime: saves.name })}</strong>
        <p>{t('Saved {date}.', { date: formatDate(saves.saved) })} {saves.held === null ? t('{runtime} has no progress yet.', { runtime: runtime.name })
          : saves.review ? t('{runtime} went on from another point, last saved {date}.', { runtime: runtime.name, date: formatDate(saves.held) })
            : t('{runtime} was last saved {date}.', { runtime: runtime.name, date: formatDate(saves.held) })}</p>
        <div className="actions">
          {saves.review
            ? <Button size="sm" variant="secondary" disabled={pending} onClick={() => onCompareSaves(saves)}>{t('Compare saves')}</Button>
            : <Button size="sm" variant="secondary" disabled={pending} onClick={() => onContinue(saves)}>{t('Continue with your latest saves')}</Button>}
          <Button size="sm" variant="quiet" disabled={pending} onClick={() => onDeclineSaves(saves)}>{t('Not now')}</Button>
        </div>
      </section>}
      {active ? <section className="glass last" aria-label={t('This session')}>
        <Numbers of={[[t('Playing for'), duration(active.seconds)], [t('Now'), metric(active.metrics.realFps, 'FPS')], [t('1% low'), metric(active.metrics.frameStats.lowOne, 'FPS')]]} />
        <div className="actions"><Button variant="quiet" size="sm" onClick={() => onDiagnostics()}>{t('Live diagnostics')}</Button></div>
      </section> : last && <section className="glass last" aria-label={t('Last session')}>
        <strong>{t('You played for {time}', { time: duration(last.seconds) })}</strong>
        <p>{howItEnded(last)}, {formatDate(last.started + last.seconds)}</p>
        {last.explanation && play.state !== 'failed' && <p>{said(last.explanation)}</p>}
        {last.metrics.realFps != null && <Numbers of={[[t('Average'), metric(last.metrics.realFps, 'FPS')], [t('1% low'), metric(last.metrics.frameStats.lowOne, 'FPS')]]} />}
        <p>{source(last, Boolean(runtime?.detailedTiming))}</p>
        <div className="actions">
          <Button variant="quiet" size="sm" onClick={() => onDiagnostics(last.id)}>{t('Full report')}</Button>
          {last.hasLog && play.state !== 'failed' && <Button variant="quiet" size="sm" onClick={() => setLogOpen(true)}>{t('View log')}</Button>}
        </div>
      </section>}
    </div>
    {runtime && settings && <section className="dock glass" aria-label={t('Quick settings')}>
      <div className="tiles">
        <Select tile className="tile-wide" label={t('Runtime')} value={runtime.id} disabled={locked} onChange={onRuntime} options={setup.runtimes.map(build => ({
          value: build.id, label: withVersion(build.name, build.version), picture: <Cover runtime={build.id} />,
          note: build.launchIssue ? t('Not ready') : build.optIn ? t('Experimental') : undefined,
        }))} />
        <ModsTile mods={mods} on={setup.playWithMods} onChange={onPlayWithMods} disabled={locked} open={() => open('Mods')} />
        <Select tile label={t('Graphics preset')} value={settings.preset} disabled={locked} onChange={preset => onSettings(resolvePreset(runtime, settings, preset))}
          options={availablePresets(runtime, settings.preset).map(preset => ({ value: preset, label: presetName(preset), note: presetNote(runtime, preset) }))} />
        {/* What this runtime fixes is on the Graphics page. */}
        {quickControls(runtime, settings).filter(control => control.choices.length > 1 && !control.unavailable).map(control => <Select key={control.id} tile label={control.label}
          title={control.description} value={control.value} disabled={locked} options={control.choices} onChange={value => {
            const choice = control.choices.find(choice => choice.value === value)
            if (choice) onSettings(choice.settings)
          }} />)}
        <button type="button" className="tile-all" title={t('All graphics settings')} aria-label={t('All graphics settings')} onClick={() => open('Graphics')}><SlidersHorizontal size={18} aria-hidden /><small>{t('All settings')}</small></button>
      </div>
      <PresetState runtime={runtime} settings={settings} disabled={locked} change={onSettings} undo={onUndo} />
      {setup.playWithMods && mods.supported && mods.enabled > 0 && !mods.ready && <div className="preset-state">
        <State tone="warn">{t('Your mods need a look before Play can load them.')}</State>
        <Button variant="quiet" size="sm" onClick={() => open('Mods')}>{t('Open Mods')}</Button>
      </div>}
    </section>}
    {logOpen && last && <SessionLogDialog session={last} onClose={() => setLogOpen(false)} />}
  </div>
}

const NAMED = 6

/** Names what may have made a session with mods fail, and gets the user playing again. */
function Suspects({ mods: { compared, changed, undo }, disabled, onTakeBack, onWithout }: {
  mods: ModSuspects; disabled: boolean; onTakeBack: () => void; onWithout: () => void
}) {
  const names = changed.map(mod => !mod.updated ? t('{mod} (new)', { mod: mod.name })
    : mod.version && mod.versionBefore ? t('{mod} ({before} to {version})', { mod: mod.name, before: mod.versionBefore, version: mod.version }) : t('{mod} (updated)', { mod: mod.name }))
  const rest = names.length - NAMED
  return <section className="question" aria-labelledby="suspects">
    <strong id="suspects">{!compared ? t('This session had mods on')
      : changed.length ? t('Mods changed since the last session that went well') : t('Your mods did not change')}</strong>
    <p>{!compared ? t('No session with them has gone well yet, so one of them may be the reason.')
      : changed.length ? `${rest > 0 ? t('{names} and {count} more', { names: names.slice(0, NAMED).join(', '), count: rest }) : names.join(', ')}.`
        : t('The last session that went well had the same ones, so they are probably not the reason.')} {t('Without mods, you play with your normal saves.')}</p>
    <div className="actions">
      {undo && <Button size="sm" variant="secondary" disabled={disabled} onClick={onTakeBack}>{undoing[undo]}</Button>}
      <Button size="sm" variant={undo ? 'quiet' : 'secondary'} disabled={disabled} onClick={onWithout}>{t('Play without mods')}</Button>
    </div>
  </section>
}

const undoing = { turnOff: t('Turn off and retry'), goBack: t('Go back and retry'), both: t('Undo and retry') }

/** A number that nobody reported stays empty. */
function Numbers({ of }: { of: [label: string, value: string][] }) {
  return <dl className="numbers">{of.map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}</dl>
}

/** How a session ended, in words. */
function howItEnded({ outcome }: Session) {
  switch (outcome) {
    case 'Completed': return t('Ended normally')
    case 'Stopped': return t('Stopped from the launcher')
    case 'Failed': return t('Ended with an error')
    // The launcher was closed meanwhile.
    default: return t('How it ended is not known')
  }
}

/** Where the numbers of a session come from, or why there are none. */
function source({ metrics: { realFps, periodicFps, frameStats } }: Session, canMeasure: boolean) {
  if (realFps == null) return [t('The runtime reported no frame rate.'), canMeasure && t('Diagnostic Play measures it.')].filter(Boolean).join(' ')
  if (!periodicFps) return t('Measured from the time of every picture.')
  return frameStats.lowOne == null ? t('As the runtime reports it.') : t('As the runtime reports it, with the 1% low from its picture times.')
}

/** The button of the page. */
function Go({ stops, ...props }: ComponentProps<'button'> & { stops?: boolean }) {
  return <button type="button" className={clsx('go', stops && 'go-stop')} {...props} />
}

/** It appears under the pointer that just pressed Play, so the second half of
 * a double click does not count. */
function Cancel({ disabled, onClick }: { disabled: boolean; onClick: () => void }) {
  const [since] = useState(() => Date.now())
  return <Go stops disabled={disabled} onClick={() => { if (Date.now() - since > 500) onClick() }}><X size={20} /> {t('Cancel')}</Go>
}

/** The one thing to do next. */
function MainAction({ play, pending, ending, onPlay, onAcceptAndPlay, onSetUp, onStop, onCheckAgain, onFindGame, open }: {
  play: PlayState; pending: boolean; ending: boolean
  onPlay: () => void; onAcceptAndPlay: () => void
} & Pick<Props, 'onSetUp' | 'onStop' | 'onCheckAgain' | 'onFindGame' | 'open'>) {
  const main = { disabled: pending }
  switch (play.state) {
    case 'ready': return <Go {...main} onClick={onPlay}><Play size={20} fill="currentColor" /> {t('Play')}</Go>
    case 'failed': return <Go {...main} onClick={onPlay}><RotateCw size={20} /> {t('Retry')}</Go>
    case 'setupMissing': return <Go {...main} onClick={() => onSetUp(play.missing.command)}><Wrench size={20} /> {t('Set up')}</Go>
    // Both work while the rest of the page waits.
    case 'preparing': return <Cancel disabled={ending} onClick={onStop} />
    case 'running':
    case 'stopping': return <Go stops onClick={onStop} disabled={ending || play.state === 'stopping'}>
      <Square size={17} fill="currentColor" /> {play.state === 'stopping' ? t('Stopping') : t('Stop')}
    </Go>
    case 'blocked': switch (play.fix) {
      case 'accept': return <Go {...main} onClick={onAcceptAndPlay}><ShieldCheck size={20} /> {t('Accept & Play')}</Go>
      case 'gameFolder': return <Go {...main} onClick={onFindGame}><FolderOpen size={20} /> {t('Find the game')}</Go>
      case 'runtimes': return <Go {...main} onClick={() => open('Runtimes')}><Boxes size={20} /> {t('Choose a runtime')}</Go>
      case 'checkAgain': return <Go {...main} onClick={onCheckAgain}><RefreshCw size={20} /> {t('Check again')}</Go>
      case null: return <Go {...main} disabled><Play size={20} fill="currentColor" /> {t('Play')}</Go>
    }
  }
}

const PREFLIGHT_INTERVAL = 15_000

/** Polls the pre-launch checks while Play is open and no session runs. They
 * take a third of a second, so the last ones stay for the next visit. */
export function usePreflight(runtime: string | undefined, wanted: boolean) {
  const [preflight, setPreflight] = useState<Preflight | null>(null)
  useEffect(() => {
    if (!runtime || !wanted) return
    let canceled = false
    const end = repeat(async () => {
      try {
        const next = await api.preflight()
        if (!canceled) setPreflight(next)
      } catch {
        // Keep the last result. A failed probe never blocks Play on its own.
      }
      return PREFLIGHT_INTERVAL
    })
    return () => { canceled = true; end() }
  }, [runtime, wanted])
  return preflight?.runtime === runtime ? preflight : null
}

/** Asks for more recent saves whenever Play opens, the runtime changes or a
 * session ended. An answer counts only for the runtime it was given for. */
export function useLatestSaves(runtime: Runtime | undefined, wanted: boolean) {
  const [saves, setSaves] = useState<LatestSaves | null>(null)
  const [turn, setTurn] = useState(0)
  const [id, root] = [runtime?.id, runtime?.root]
  useEffect(() => {
    if (!id || !wanted) return
    let canceled = false
    // Without an answer there is nothing to offer, and Play works as before.
    api.latestSaves().catch(() => null).then(next => { if (!canceled) setSaves(next) })
    return () => { canceled = true }
  }, [id, root, wanted, turn])
  return { saves: saves?.target === runtime?.profile ? saves : null, askAgain: () => { setSaves(null); setTurn(turn => turn + 1) } }
}

/** Shown only when a pre-launch check needs attention, and only those checks. */
function PreflightChecks({ preflight }: { preflight: Preflight }) {
  const attention = preflight.checks.filter(check => check.state !== 'Ok')
  if (!attention.length) return null
  return <section aria-label={t('Before you play')}><ul className="checks">
    {attention.map(check => {
      const blocking = check.state === 'Fail'
      const Symbol = blocking ? CircleX : TriangleAlert
      return <li key={check.id}><Symbol className={blocking ? 'bad' : 'warn'} role="img" aria-label={blocking ? t('Blocking') : t('Warning')} />
        <div><strong>{said(check.label)}</strong><p>{said(check.detail)}</p></div></li>
    })}
  </ul></section>
}

/** The mods Play would load for the selected runtime: the active profile of
 * its installation. Mods load only where the runtime contract reports
 * verified support; the backend checks everything again at launch. */
export const MODDED_UNAVAILABLE = t('This runtime cannot load mods. Play starts without them.')

type Mods = { known: boolean; profile: string | null; enabled: number; supported: boolean; ready: boolean }

/** `busy`: a start or a session is under way. Afterwards the mods are read
 * again, because a start may have turned some off. */
function useMods(setup: Setup, runtime: Runtime | undefined, busy: boolean): Mods {
  const installation = runtime && setup.installations.find(item => item.runtimeId === runtime.id && item.active)?.installationId
  const supported = runtime?.contract?.capabilities.mods.state === 'available'
  const [read, setRead] = useState<{ installation: string; profile: ProfileView | null }>()
  const known = read !== undefined && read.installation === installation
  const profile = known ? read.profile : null
  useEffect(() => {
    if (!installation || (busy && known)) return
    let current = true
    modsApi.state(installation).then(view => {
      const profiles = view.profiles?.installationId === installation ? view.profiles : null
      return profiles?.profiles.find(item => item.id === profiles.selected)
        ?? profiles?.profiles.find(item => item.id === 'default') ?? profiles?.profiles[0] ?? null
    }).catch(() => null).then(profile => { if (current) setRead({ installation, profile }) })
    return () => { current = false }
    // Not `known`: it changes because of this.
  }, [installation, busy])
  return {
    known: !installation || known,
    profile: profile?.name ?? null,
    enabled: profile?.mods.filter(mod => mod.enabled).length ?? 0,
    supported,
    ready: Boolean(profile?.plan.deployable),
  }
}

/** Whether Play loads the mods. Without any that could load, it leads to them. */
function ModsTile({ mods, on, onChange, disabled, open }: {
  mods: Mods; on: boolean; onChange: (on: boolean) => void; disabled: boolean; open: () => void
}) {
  if (!mods.supported || !mods.enabled) {
    const state = !mods.supported ? t('Not with this one') : mods.known ? t('None yet') : '…'
    const name = !mods.supported ? t('Mods: not with this one') : mods.known ? t('Mods: none yet') : t('Mods: …')
    return <button type="button" className="tile-open" disabled={!mods.supported} aria-label={name}
      title={mods.supported ? t('Open the Mods page') : MODDED_UNAVAILABLE} onClick={open}><small>{t('Mods')}</small><strong>{state}</strong></button>
  }
  return <Select tile label={t('Mods')} value={on ? 'on' : 'off'} disabled={disabled} onChange={choice => onChange(choice === 'on')} options={[
    { value: 'on', label: plural(mods.enabled, 'On, {count} mod', 'On, {count} mods'), note: t('{profile}, with its own saves', { profile: mods.profile }) },
    { value: 'off', label: t('Off'), note: t('Play starts without mods, with your normal saves') },
  ]} />
}

/** Says when a session that should have run offline kept network access. */
export function networkNotice(session: Session | null | undefined, running: boolean): string | null {
  const network = session?.network
  if (network?.state !== 'open') return null
  switch (network.reason) {
    case 'setup': return running
      ? t('The game has network access, because umu-launcher had to download its runtime first. The next Play runs the game without network.')
      : t('The last session had network access, because umu-launcher had to download its runtime first. The next Play runs the game without network.')
    case 'no-bubblewrap': return running
      ? t('The game has network access, because bubblewrap is not installed. Install the bubblewrap package to play without network.')
      : t('The last session had network access, because bubblewrap is not installed. Install the bubblewrap package to play without network.')
    case 'no-namespace': return running
      ? t("The game has network access, because bubblewrap cannot create a network namespace on this system (unprivileged user namespaces may be turned off). The session log has bubblewrap's message.")
      : t("The last session had network access, because bubblewrap cannot create a network namespace on this system (unprivileged user namespaces may be turned off). The session log has bubblewrap's message.")
  }
}
