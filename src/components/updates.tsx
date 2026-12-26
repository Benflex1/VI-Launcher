import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react'
import { ArrowUpRight, BellOff, Clock, Copy, Download, RefreshCw, RotateCw, SquareTerminal } from 'lucide-react'
import { api, type CatalogRuntime, type LauncherUpdate, type UpdateChannel, type UpdateProblem } from '@/lib/api'
import { address, modsApi, newAbout, type RuntimeUpdates, type Update } from '@/lib/mods'
import { Button } from './ui/button'
import { Menu, Select } from './ui/menu'
import { ModPicture, type ModInstalls } from './mod-browser'
import { InstallState, useInstallProgress } from './needs'
import { InstallQuestion, toUpdate, type RuntimeInstalls } from './runtime-install'
import { Markdown } from './text'
import { BusyButton, Cover, Empty, formatBytes, formatDate, formatDay, Mark, More, Notice, Page, Row, Section, Toggle, type Run } from './shared'
import { listing, plural, rich, said, t } from '@/lib/language'

const REMIND_DAYS = 3
/** How often the back end is asked whether the daily check is due. */
const HOUR = 3_600_000

/** Installs the newer launcher. It lives in the application shell, so that an
 * update goes on while another page is open. */
function useLauncherInstaller(onUpdate: (update: LauncherUpdate) => void) {
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  /** Resolves to the reason why it did not work, if it did not. */
  const attempt = useCallback(async (action: () => Promise<void>) => {
    setBusy(true)
    setError('')
    try {
      await action()
    } catch (reason) {
      setError(String(reason))
      return String(reason)
    } finally {
      setBusy(false)
    }
  }, [])
  /** Download, check, put in place, and restart if wanted. */
  const install = useCallback((restart: boolean) => attempt(async () => {
    const view = await api.installLauncherUpdate(false)
    onUpdate(view)
    if (view.install.ready && restart) await api.restartLauncher()
  }), [attempt, onUpdate])
  /** The user's setting: the new version is used from the next start. */
  const installQuietly = useCallback(() => attempt(async () => onUpdate(await api.installLauncherUpdate(true))), [attempt, onUpdate])
  const restart = useCallback(() => attempt(api.restartLauncher), [attempt])
  return { busy, error, install, installQuietly, restart }
}

/** Why the update of a runtime asks the user something first. */
function question(runtime: CatalogRuntime) {
  if (runtime.movedFrom) return t('Its updates now come from {url}, no longer from {before}.', { url: address(runtime.url), before: address(runtime.movedFrom) })
  const missing = toUpdate(runtime).build && !runtime.cost ? runtime.buildMissing : runtime.missing
  return missing ? t('It needs {what} first.', { what: listing([...missing.packages, ...missing.downloads.map(download => download.name)]) || t('something more') }) : null
}

export type Updates = ReturnType<typeof useUpdates>

/** Everything that has a newer version: the runtimes, their mods and Pierhead
 * itself. The application shell holds it for the count in the rail, and because
 * updates go on while another page is open. */
export function useUpdates({ on, atMods, installs, modInstalls, say }: {
  /** Not during the first run, and not with synthetic data. */
  on: boolean
  /** The user is changing what there is to update. */
  atMods: boolean
  installs: RuntimeInstalls
  modInstalls: ModInstalls
  say: (text: string, error?: boolean) => void
}) {
  const [launcher, setLauncher] = useState<LauncherUpdate | null>(null)
  const [mods, setMods] = useState<RuntimeUpdates[]>([])
  const [problems, setProblems] = useState<UpdateProblem[]>([])
  const [all, setAll] = useState(false)
  const cancelled = useRef(false)
  const installer = useLauncherInstaller(setLauncher)
  const { installQuietly } = installer
  const { read } = installs
  const working = all || installs.installing !== null || modInstalls.installing !== null || installer.busy
  const busy = useRef(working)
  busy.current = working

  // Without these the pages still work, so what fails here is not announced.
  const readMods = useCallback(() => modsApi.allUpdates().then(setMods).catch(() => undefined), [])
  const check = useCallback(async (automatic: boolean) => {
    const { launcher, problems } = await api.checkUpdates(automatic)
    setLauncher(launcher)
    if (!automatic || problems.length) setProblems(problems)
    await Promise.all([read(), readMods()])
    return launcher
  }, [read, readMods])
  useEffect(() => { api.launcherUpdate().then(setLauncher).catch(() => undefined) }, [])
  useEffect(() => { if (on) void read() }, [on, read])
  useEffect(() => { if (on && !atMods) void readMods() }, [on, atMods, modInstalls.ended, readMods])
  // The back end knows what the user agreed to and when a check is due. It
  // reaches the network once a day at most, and never during a session.
  const agreed = on && Boolean(launcher?.autoCheck)
  const everything = Boolean(launcher?.everything)
  useEffect(() => {
    if (!agreed) return
    const look = async () => {
      if (busy.current) return
      const { available, hidden, autoInstall, install } = await check(true)
      if (available && !hidden && autoInstall && install.kind === 'appImage' && install.ready !== available.version && !busy.current) await installQuietly()
    }
    const again = () => void look().catch(() => undefined)
    again()
    const timer = window.setInterval(again, HOUR)
    return () => window.clearInterval(timer)
  }, [agreed, everything, check, installQuietly])

  const runtimes = (installs.catalog ?? []).filter(runtime => runtime.installed && runtime.newer?.length && !runtime.stays && !runtime.retired && !runtime.unavailable)
  const release = launcher?.available ?? null
  const modUpdates = mods.flatMap(runtime => runtime.updates)
  const plain = {
    runtimes: runtimes.filter(runtime => !question(runtime)),
    mods: modUpdates.filter(update => update.plain),
    launcher: release && launcher?.install.kind !== 'other' ? release : null,
  }
  /** What is being installed now. */
  const current = installer.busy ? 'Pierhead' : modInstalls.installing?.name ?? installs.catalog?.find(runtime => runtime.id === installs.installing)?.name
  const total = runtimes.length + modUpdates.length + Number(release !== null)
  return {
    launcher, setLauncher, installer, runtimes, mods, problems, check, working, all, current, total,
    /** What the rail announces. */
    count: total - Number(Boolean(release && launcher?.hidden)),
    /** How many Update all makes, and whether Pierhead is one of them. */
    plain: plain.runtimes.length + plain.mods.length + Number(plain.launcher !== null),
    restarts: plain.launcher !== null,
    /** One after the other, Pierhead last because it restarts. One that fails
     * does not keep the others from theirs. */
    updateAll: async () => {
      const told: string[] = []
      let failed = false
      const tell = (text: string, error = false) => {
        told.push(text)
        failed ||= error
      }
      cancelled.current = false
      setAll(true)
      for (const runtime of plain.runtimes) if (!cancelled.current) await installs.update(runtime, tell)
      if (plain.mods.length && !cancelled.current) await modInstalls.updateAll(plain.mods, tell)
      if (plain.launcher && !cancelled.current) {
        // The user has to be able to read what went wrong.
        const problem = await installer.install(!failed)
        tell(problem ?? t('Pierhead {version} is installed and starts the next time you open it.', { version: plain.launcher.version }), problem !== undefined)
      }
      setAll(false)
      say(told.join(' '), failed)
    },
    cancel: () => {
      cancelled.current = true
      modInstalls.cancel()
    },
  }
}

type Daily = 'never' | 'launcher' | 'everything'

export function UpdatesPage({ updates, installs, modInstalls, run, pending, playing, mock, back, openMod }: {
  updates: Updates
  installs: RuntimeInstalls
  modInstalls: ModInstalls
  run: Run
  pending: boolean
  playing: boolean
  /** Synthetic mode never contacts the network. */
  mock: boolean
  back: () => void
  /** The page of a mod whose update wants a look first. */
  openMod: (installation: string, id: string) => void
}) {
  const { launcher, runtimes, mods, all, working, total } = updates
  const toSettings = { label: t('Back to Settings'), open: back }
  if (!launcher) return <Page title={t('Updates')} back={toSettings}><p className="text">{t('Reading update settings…')}</p></Page>

  const locked = pending || playing || mock || working
  const problems = [...launcher.error ? [{ name: 'Pierhead', reason: launcher.error }] : [], ...updates.problems]
  const staying = (installs.catalog ?? []).filter(runtime => runtime.installed && runtime.stays && !runtime.retired)
  const change = (settings: Partial<Pick<LauncherUpdate, 'autoCheck' | 'everything' | 'autoInstall' | 'channel'>>) => void run(async () => {
    const { autoCheck, everything, autoInstall, channel } = { ...launcher, ...settings }
    updates.setLauncher(await api.launcherUpdateSettings(autoCheck, everything, autoInstall, channel))
  }, t('Saved'))
  return <Page title={t('Updates')} back={toSettings} actions={<BusyButton variant="secondary" busy={pending} disabled={mock || working} onClick={() => void run(async () => { await updates.check(false) })}><RefreshCw /> {t('Check for updates')}</BusyButton>}>
    {mock && <Notice>{t('Update checks are disabled in synthetic mode.')}</Notice>}
    {problems.length > 0 && <Notice error>
      {problems.map(({ name, reason }) => <p key={`${name} ${reason}`}><strong>{name}</strong>: {said(reason)}</p>)}
      {launcher.lastChecked !== null && <p>{t('What is shown is from the last check that worked.')}</p>}
    </Notice>}

    {total > 0 ? <Section label={t('Updates')} title={all && updates.current ? t('Updating {name}', { name: updates.current }) : plural(total, '{count} update', '{count} updates')} aside={all ? <Button variant="quiet" onClick={updates.cancel}>{t('Cancel')}</Button>
        : total > 1 && updates.plain > 0 && <Button disabled={locked} onClick={() => void updates.updateAll()}><Download /> {updates.plain === total ? t('Update all') : t('Update {some} of {total}', { some: updates.plain, total })}</Button>}>
      <p className="text">
        {playing ? t('You can update when the game has ended.') : [
          total > Number(launcher.available !== null) ? t('Saves and settings stay, and runtimes and mods can go back to the version before.') : t('Your saves and settings stay.'),
          total > 1 && updates.restarts && t('Pierhead restarts at the end.'),
        ].filter(Boolean).join(' ')}
      </p>
      <div className="rows">
        {launcher.available && <OwnUpdate launcher={launcher} updates={updates} locked={locked} pending={pending} run={run} />}
        {runtimes.map(runtime => <RuntimeUpdate key={runtime.id} runtime={runtime} installs={installs} locked={locked} all={all} />)}
        {mods.flatMap(({ installation, name, updates }) => updates.map(update => <ModUpdate key={`${installation} ${update.offer.id}`}
          update={update} runtime={name} installs={modInstalls} locked={locked} all={all} look={() => openMod(installation, update.offer.id)} />))}
      </div>
    </Section>
      : <Empty title={!launcher.lastChecked ? t('Not checked yet') : launcher.othersChecked ? t('Everything is up to date') : t('Pierhead is up to date')}>
        {!launcher.lastChecked ? t('Check for new versions of Pierhead, your runtimes and your mods.')
          : launcher.othersChecked ? t('Pierhead, your runtimes and your mods have their newest versions.') : t('Your runtimes and mods were not checked yet. Check for updates to look for them too.')}
      </Empty>}
    {staying.map(({ id, name, installed }) => <p className="text" key={id}>{t('{name} stays on {tag}, as you chose on the Runtimes page.', { name, tag: installed?.tag })}</p>)}

    <Section title={t('New versions')} aside={<p>{launcher.lastChecked ? t('You have Pierhead {version}, last checked {date}', { version: launcher.installed, date: formatDate(launcher.lastChecked) }) : t('You have Pierhead {version}', { version: launcher.installed })}</p>}>
      <div className="rows">
        <Row title={t('Look once a day')} description={t('While Pierhead is open, never during a session. You decide what is installed.')}>
          <Select<Daily> label={t('Look once a day')} value={!launcher.autoCheck ? 'never' : launcher.everything ? 'everything' : 'launcher'} disabled={pending || mock}
            onChange={daily => change({ autoCheck: daily !== 'never', everything: daily === 'everything', ...daily === 'never' && { autoInstall: false } })} options={[
              { value: 'never', label: t('Never, only when I ask') },
              { value: 'launcher', label: t('For Pierhead') },
              { value: 'everything', label: t('For everything'), note: t('Pierhead, runtimes and mods.') },
            ]} />
        </Row>
        {launcher.install.kind === 'appImage' && <Row title={t('Install new versions of Pierhead')} description={t('After the daily check. The next start has it.')}>
          <Toggle aria-label={t('Install new versions of Pierhead')} checked={launcher.autoCheck && launcher.autoInstall} disabled={pending || mock || !launcher.autoCheck}
            onChange={event => change({ autoInstall: event.target.checked })} />
        </Row>}
        <Row title={t('Versions of Pierhead')} description={t('Pre-releases are alpha, beta and release-candidate builds.')}>
          <Select<UpdateChannel> label={t('Versions of Pierhead')} value={launcher.channel} disabled={pending || mock} onChange={channel => change({ channel })} options={[
            { value: 'stable', label: t('Stable releases') },
            { value: 'prerelease', label: t('Pre-releases'), note: t('Newer, and less tried.') },
          ]} />
        </Row>
      </div>
      {launcher.install.previous && <p className="text">{rich('The version of Pierhead before the last update is kept at {path}.', { path: <code>{launcher.install.previous}</code> })}</p>}
      <p className="text">
        {rich("{title} A check asks {address} for the releases of Pierhead. When it is for everything, it also asks the projects of your runtimes for their releases and the publishers of your mods for their lists. They see your IP address and a generic client name; Pierhead sends no identifiers, versions, usage data or paths, and there is no telemetry. Only Pierhead can update without a click, when you turned that on, and only a file with Pierhead's signature is installed.", { title: <strong>{t('Network use.')}</strong>, address: <code>{launcher.endpoint.replace('https://', '').split('?')[0]}</code> })}
      </p>
    </Section>
  </Page>
}

/** One thing with a newer version, what becomes of it, and the button for it. */
function Line({ picture, name, change, notes, below, children }: {
  picture: ReactNode; name: string; change: ReactNode; notes: { version: string; released: string; changelog: string }[]
  /** Takes the place under the line while something happens. */
  below?: ReactNode; children?: ReactNode
}) {
  return <div className="update" role="group" aria-label={name}>
    <div className="row mod-line">{picture}<div><strong>{name}</strong>{change}</div>{children}</div>
    {below}
    {notes.length > 0 && <More summary={t('What is new')}>
      {notes.map(({ version, released, changelog }) => notes.length === 1 ? <Notes key={version} text={changelog} />
        : <Section key={version} title={version} label={`${name} ${version}`} aside={released && <p>{formatDay(released)}</p>}><Notes text={changelog} /></Section>)}
    </More>}
  </div>
}

const Notes = ({ text }: { text: string }) => text ? <Markdown text={text} /> : <p className="text">{t('Nothing was written about this version.')}</p>

function RuntimeUpdate({ runtime, installs, locked, all }: { runtime: CatalogRuntime; installs: RuntimeInstalls; locked: boolean; all: boolean }) {
  const { id, name, installed, newer = [] } = runtime
  const why = question(runtime)
  const asked = installs.question?.runtime.id === id ? installs.question : null
  const working = installs.installing === id
  const built = runtime.cost ?? installed?.built
  return <Line picture={<Cover runtime={id} />} name={name} notes={newer} change={<>
    <p>{[t('{from} to {to}', { from: installed?.tag, to: newer[0].version }), built ? t('built on this computer') : newer[0].size > 0 && t('{size} to download', { size: formatBytes(newer[0].size) })].filter(Boolean).join(', ')}</p>
    {why && <p>{why}</p>}
  </>} below={asked ? <InstallQuestion question={asked} installs={installs} onCancel={installs.dismiss} />
    : working && <InstallState progress={installs.progress} onCancel={all ? undefined : installs.cancel} />}>
    {!asked && !working && <Button variant="secondary" disabled={locked} aria-label={t('Update {name}', { name })} onClick={() => installs.ask(toUpdate(runtime))}>{why ? t('Update…') : t('Update')}</Button>}
  </Line>
}

function ModUpdate({ update, runtime, installs, locked, all, look }: { update: Update; runtime: string; installs: ModInstalls; locked: boolean; all: boolean; look: () => void }) {
  const { offer, card, plain, notes } = update
  const { version, replaces } = offer.steps[offer.steps.length - 1]
  const working = installs.installing?.id === offer.id && installs.installing.installation === offer.installation
  return <Line name={offer.name} notes={notes}
    picture={<ModPicture mod={card ?? { id: offer.id, list: 'windows', pictures: 0, icon: null, categories: [] }} />}
    change={<>
      <p>{[t('Mod for {runtime}', { runtime }), t('{from} to {to}', { from: replaces?.version, to: version }), offer.download > 0 && t('{size} to download', { size: formatBytes(offer.download) })].filter(Boolean).join(', ')}</p>
      {!plain && <p>{newAbout(update).join(' ') || t('It needs a look first.')}</p>}
    </>} below={working && <InstallState progress={installs.progress} onCancel={all ? undefined : installs.cancel} />}>
    {!working && (plain ? <Button variant="secondary" disabled={locked} aria-label={t('Update {name}', { name: offer.name })} onClick={() => void installs.install(offer)}>{t('Update')}</Button>
      : <Button variant="secondary" aria-label={t('Look at {name}', { name: offer.name })} onClick={look}>{t('Look at it')}</Button>)}
  </Line>
}

/** The newer version of Pierhead itself. */
function OwnUpdate({ launcher, updates: { installer, setLauncher, all }, locked, pending, run }: { launcher: LauncherUpdate; updates: Updates; locked: boolean; pending: boolean; run: Run }) {
  const progress = useInstallProgress(installer.busy)
  const release = launcher.available!
  const { kind, command, ready } = launcher.install
  /** The new version is in place and starts next time. */
  const waiting = ready === release.version
  const copy = () => void run(() => navigator.clipboard.writeText(command), t('Command copied'))
  const dismiss = (remindLater: boolean) => void run(async () => {
    setLauncher(await api.dismissLauncherUpdate(release.version, remindLater))
  }, remindLater ? t('Reminder set for {days} days', { days: REMIND_DAYS }) : t('Version {version} is not announced any more', { version: release.version }))
  return <Line picture={<span className="picture own" aria-hidden><Mark /></span>} name="Pierhead"
    notes={[{ version: release.version, released: release.publishedAt ?? '', changelog: release.notes }]} change={<>
      <p>{[t('{from} to {to}', { from: launcher.installed, to: release.version }), release.prerelease && t('a pre-release')].filter(Boolean).join(', ')}</p>
      {waiting ? <p>{t('It is installed and starts the next time you open Pierhead.')}</p>
        : kind === 'package' ? <p>{t('Your system asks for your password to install the package.')}</p>
          : kind === 'other' && <p>{t('This copy did not come from a release, so it cannot update itself. The command installs the newest release.')}</p>}
      {launcher.hidden && <p>{launcher.hidden === 'dismissed' ? t('You dismissed this version, so it is not announced. A newer one is.') : t('A reminder is set, so it is not announced for now. A newer one is.')}</p>}
    </>} below={<>
      {kind === 'other' && !waiting && <div className="terminal"><code>{command}</code>
        <Button variant="secondary" onClick={copy}><Copy /> {t('Copy command')}</Button></div>}
      {installer.busy && !waiting && <InstallState progress={progress} onCancel={all ? undefined : () => void api.cancelRuntimeInstall()} />}
      {installer.error && <Notice error>{installer.error}</Notice>}
    </>}>
    <div className="actions">
      {waiting ? <Button variant="secondary" disabled={locked} onClick={() => void installer.restart()}><RotateCw /> {t('Restart now')}</Button>
        : kind !== 'other' && !installer.busy && <Button variant="secondary" disabled={locked} onClick={() => void installer.install(true)}>{t('Update and restart')}</Button>}
      <Menu label={t('More about Pierhead {version}', { version: release.version })} actions={[
        { label: t('View release'), icon: <ArrowUpRight />, onSelect: () => void run(() => api.openReleaseLink(release.pageUrl)) },
        kind !== 'other' && !waiting && { label: t('Copy the terminal command'), icon: <SquareTerminal />, note: t('Updates Pierhead without this page.'), onSelect: copy },
        !launcher.hidden && !waiting && { label: t('Remind me in {days} days', { days: REMIND_DAYS }), icon: <Clock />, disabled: pending, onSelect: () => dismiss(true) },
        !launcher.hidden && !waiting && { label: t('Dismiss this version'), icon: <BellOff />, note: t('It is not announced any more.'), disabled: pending, onSelect: () => dismiss(false) },
      ]} />
    </div>
  </Line>
}
