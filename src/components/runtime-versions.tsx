import { Download, Undo2 } from 'lucide-react'
import { useEffect, useState } from 'react'
import { api, type CatalogRuntime, type RuntimeVersion } from '@/lib/api'
import { Button } from './ui/button'
import { Markdown } from './text'
import type { RuntimeInstalls } from './runtime-install'
import { formatBytes, formatDay, More, Notice, Row, Section, State, Toggle } from './shared'
import { t } from '@/lib/language'

/** The version of an installed runtime: staying on it, the one before it, and
 * every other one its project publishes. */
export function RuntimeVersions({ runtime, installs, busy }: { runtime: CatalogRuntime; installs: RuntimeInstalls; busy: boolean }) {
  const [open, setOpen] = useState(false)
  const { installed, previous, stays } = runtime
  const over = Boolean(runtime.retired ?? runtime.unavailable)
  if (!installed || (over && !previous)) return null
  return <Section title={t('Version')}>
    <div className="rows">
      {!over && <Row title={t('Stay on {version}', { version: installed.tag })} description={t('No updates are offered while this is on.')}>
        <Toggle aria-label={t('Stay on {version}', { version: installed.tag })} checked={Boolean(stays)} disabled={busy} onChange={event => void installs.stay(runtime, event.target.checked)} />
      </Row>}
      {previous && <Row title={t('Go back to {version}', { version: previous })} description={t('The version you had before is still on this computer. Saves and settings stay.')}>
        <Button variant="secondary" disabled={busy} onClick={() => installs.goBack(runtime)}><Undo2 /> {t('Go back')}</Button>
      </Row>}
    </div>
    {!over && <More summary={t('All versions')} onOpen={() => setOpen(true)}>
      {/* What is here is asked again after every change. */}
      {open && <Published key={`${installed.tag} ${previous}`} runtime={runtime} installs={installs} busy={busy} />}
    </More>}
  </Section>
}

function Published({ runtime, installs, busy }: { runtime: CatalogRuntime; installs: RuntimeInstalls; busy: boolean }) {
  const [versions, setVersions] = useState<RuntimeVersion[] | null>(null)
  const [problem, setProblem] = useState('')
  const [round, setRound] = useState(0)
  useEffect(() => {
    let current = true
    setProblem('')
    api.runtimeVersions(runtime.id).then(versions => { if (current) setVersions(versions) }).catch(error => { if (current) setProblem(String(error)) })
    return () => { current = false }
  }, [runtime.id, round])
  if (problem) return <>
    <Notice error>{problem}</Notice>
    <Button variant="secondary" onClick={() => setRound(round => round + 1)}>{t('Try again')}</Button>
  </>
  if (!versions) return <p className="text">{t('Asking {host} which versions there are…', { host: new URL(runtime.url).host })}</p>
  if (!versions.length) return <p className="text">{t('The project has no version that Pierhead can install and verify.')}</p>
  const newest = versions.find(version => !version.prerelease)
  const builds = Boolean(runtime.cost ?? runtime.installed?.built)
  return <div className="rows">
    {versions.map(version => <More key={version.id} summary={<>
      {version.version}
      <small>{[version.released && formatDay(version.released), version.prerelease && t('pre-release'), version === newest && t('newest')].filter(Boolean).join(', ')}</small>
      {version.here === 'present' && <State tone="good">{t('Installed')}</State>}
    </>}>
      {version.changelog ? <Markdown text={version.changelog} /> : <p className="text">{t('The project wrote nothing about this version.')}</p>}
      {version.here !== 'present' && <>
        <p className="text">{version.here === 'previous' ? <>{t('It is still on this computer.')} </> : version.size > 0 && <>{t('{size} to download.', { size: formatBytes(version.size) })} </>}
          {version === newest ? t('It replaces the version you have; saves and settings stay.') : t('After that you stay on it: no updates are offered until you want them again.')}</p>
        <Button variant="secondary" disabled={busy} onClick={() => installs.ask({ kind: 'install', runtime, build: builds, source: false, chosen: { version, stays: version !== newest } })}>
          <Download /> {builds && version.here !== 'previous' ? t('Build {version}', { version: version.version }) : t('Install {version}', { version: version.version })}</Button>
      </>}
    </More>)}
  </div>
}
