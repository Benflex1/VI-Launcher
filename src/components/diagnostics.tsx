import { Activity, Camera, CircleDot, Copy, Download, RefreshCw, Square, Terminal, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import { api, type Artifact, type Benchmark, type CnfSnapshot, type CnfSource, type Kind, type Metrics, type Runtime, type RuntimeMemory, type SessionTrace, type Settings, type Status, type Session } from '@/lib/api'
import { repeat } from '@/lib/repeat'
import { Button } from './ui/button'
import { Select } from './ui/menu'
import { duration, Empty, formatBytes, formatDate, metric, More, Notice, outcomeName, Page, Row, Section, SessionLogDialog, type Run } from './shared'
import { locale, rich, said, t } from '@/lib/language'

const tabs = ['Live', 'Sessions', 'Benchmarks', 'Recordings'] as const
type Tab = typeof tabs[number]
const tabNames: Record<Tab, string> = { Live: t('Live'), Sessions: t('Sessions'), Benchmarks: 'Benchmarks', Recordings: t('Recordings') }

export function DiagnosticsPage({ at, status, runtime, settings, pending, launchIssue, onLaunch, onStop, onImported, run, devTools }: {
  /** The session whose report the page opens at. */
  at?: string | null
  status: Status; runtime?: Runtime; settings?: Settings; pending: boolean
  launchIssue: boolean; onLaunch: (kind: Kind) => void; onStop: () => void; run: Run
  onImported: (history: Session[]) => void; devTools: boolean
}) {
  const [tab, setTab] = useState<Tab>(at ? 'Sessions' : 'Live')
  const [filter, setFilter] = useState('')
  const [follow, setFollow] = useState(true)
  const [points, setPoints] = useState<Metrics[]>([])
  const logsRef = useRef<HTMLPreElement>(null)
  const latestMetrics = useRef<Metrics | undefined>(undefined)
  const active = status.active
  const metrics = active?.metrics
  const logs = status.logs.filter(line => line.toLowerCase().includes(filter.toLowerCase())).slice(-120)
  useEffect(() => { latestMetrics.current = metrics }, [metrics])
  useEffect(() => {
    setPoints([])
    if (!active?.id || tab !== 'Live') return
    return repeat(async () => {
      const sample = latestMetrics.current
      if (sample) setPoints(prev => [...prev.slice(-39), sample])
      return 750
    })
  }, [active?.id, tab])
  useEffect(() => {
    if (follow && logsRef.current) logsRef.current.scrollTop = logsRef.current.scrollHeight
  }, [status.logs, follow, tab])
  const recordable = Boolean(settings && runtime?.recordingModes.includes(settings.mode) &&
    runtime.recordingUnsupportedOptions.every(id => {
      const current = settings.options[id]
      const option = runtime.options.find(option => option.id === id)
      const mode = runtime.modes.find(mode => mode.id === settings.mode)
      return current === undefined || current === option?.default ||
        (option?.requiresFrameGeneration && mode?.frameGeneration === 'Off')
    }))

  return <Page title={t('Diagnostics')} layout="wide"
    actions={active && <Button variant="secondary" disabled={pending || active.outcome === 'Stopping'} onClick={onStop}><Square /> {t('Stop session')}</Button>}
    tabs={<div className="tabs" role="group" aria-label={t('Diagnostics section')}>
      {(devTools ? tabs : tabs.filter(name => name !== 'Benchmarks')).map(name => <button key={name} type="button" aria-pressed={tab === name} onClick={() => setTab(name)}>{tabNames[name]}</button>)}
    </div>}>
    {tab === 'Live' && <>
      <Section title={t('This session')} aside={<p>{active ? [active.runtime, outcomeName(active.outcome), active.synthetic && t('synthetic')].filter(Boolean).join(', ') : t('No session is running')}</p>}>
        <div className="live">
          <dl className="live-numbers">
            {[
              [metrics?.periodicFps ? t('FPS, as the runtime reports') : 'FPS', metric(metrics?.realFps)],
              [t('1% low'), metric(metrics?.frameStats?.lowOne)],
              [t('Frame time'), metric(metrics?.frameMs, 'ms')],
              [t('Stutters'), metrics?.totalHitches ?? '—'],
            ].map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
          </dl>
          <MetricChart title={t('Frame time')} points={points.map(point => point.frameMs)} unit="ms" value={metric(metrics?.frameMs, 'ms')} />
        </div>
        {metrics?.pressure && <Notice error>{metrics.pressure}</Notice>}
        <div className="charts">
          <MetricChart title={t('Graphics memory')} points={points.map(point => point.vramBytes)} total={metrics?.vramTotal} unit="GiB"
            value={formatBytes(metrics?.vramBytes)} peak={metrics?.peaks.vramBytes} />
          <MetricChart title={t('Memory of the game')} points={points.map(point => point.ramBytes)} unit="GiB"
            value={formatBytes(metrics?.ramBytes)} peak={metrics?.peaks.ramBytes} />
        </div>
        <More summary={t('All numbers')}>
          <dl className="stats">
            {[
              [t('Generated FPS, measured'), metric(metrics?.generatedFps)],
              [t('0.1% low'), metric(metrics?.frameStats?.lowTenth, 'FPS')],
              [t('CPU preparation'), metric(metrics?.cpuPrepMs, 'ms')],
              [t('Free memory'), formatBytes(metrics?.hostAvailable)],
              [t('Shared graphics memory (GTT)'), formatBytes(metrics?.gttBytes)],
              [t('Peak GTT, sampled'), formatBytes(metrics?.peaks.gttBytes)],
              [t('Memory pressure (PSI full, 10 s)'), metrics?.hostPsiFull == null ? '—' : `${metrics.hostPsiFull.toFixed(2)}%`],
              [t('Swap in, pages per sample'), metrics?.hostSwapInPages ?? '—'],
              [t('Swap out, pages per sample'), metrics?.hostSwapOutPages ?? '—'],
              [t('Anonymous memory of the game'), formatBytes(metrics?.scopeAnonBytes)],
              [t('File-backed memory of the game'), formatBytes(metrics?.scopeFileBytes)],
            ].map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
          </dl>
          <p className="text">{t('Lows cover the last 2,048 real pictures, and a stutter is one that took 50 ms or longer. Graphics memory, free memory, pressure and swap are those of the whole computer.')}</p>
        </More>
        {metrics?.runtimeMemory && <RuntimeMemoryDetails memory={metrics.runtimeMemory} />}
      </Section>
      <Section title={t('Live log')} aside={<div className="actions">
        <input aria-label={t('Filter logs')} className="text-input" placeholder={t('Filter logs')} value={filter} onChange={event => setFilter(event.target.value)} />
        <label className="check"><input type="checkbox" checked={follow} onChange={event => setFollow(event.target.checked)} /> {t('Follow')}</label>
      </div>}>
        <pre className="log" ref={logsRef} tabIndex={0} aria-label={t('Runtime log')}>{logs.length ? logs.join('\n') : filter ? t('No matching log lines.') : t('Session output will appear here.')}</pre>
      </Section>
      {!active && <CnfSidecarPanel pending={pending} onImported={onImported} run={run} />}
    </>}
    {tab === 'Sessions' && <Sessions at={at} history={status.history} pending={pending} run={run} />}
    {tab === 'Benchmarks' && devTools && <Benchmarks pending={pending} run={run} runtime={runtime} active={active} launchIssue={launchIssue} onLaunch={onLaunch} onStop={onStop} />}
    {tab === 'Recordings' && <Recordings pending={pending} run={run} active={active} launchIssue={launchIssue}
      capture={Boolean(runtime?.capture)} recordable={recordable} runtime={runtime} onLaunch={onLaunch} />}
  </Page>
}

function swapPages(incoming?: number | null, outgoing?: number | null) {
  return incoming == null || outgoing == null ? null : incoming + outgoing
}

function timelineTime(ms: number) {
  const seconds = Math.floor(ms / 1000)
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`
}

function MetricChart({ title, points, total, value, unit, peak, timeline }: {
  title: string; points: (number | null)[]; total?: number | null; value: string; peak?: number | null; unit: 'ms' | 'GiB' | '%' | 'pages'
  timeline?: { times: number[]; start: number; end: number; marker?: number }
}) {
  const values = points.filter((sample): sample is number => sample != null)
  const scale = unit === 'GiB' ? 1024 ** 3 : 1
  const headroom = Math.max(total ?? 0, ...values, scale)
  const step = unit === 'ms' ? 10 : scale
  const ceiling = Math.ceil(headroom / step) * step
  const axis = (value: number) => Number((value / scale).toFixed(1))
  let previousMissing = true
  const trace = points.map((point, index) => {
    if (point == null) { previousMissing = true; return '' }
    const start = previousMissing
    previousMissing = false
    const x = timeline ? (timeline.times[index] - timeline.start) * 240 / (timeline.end - timeline.start)
      : 240 - (points.length - 1 - index) * 240 / 39
    return `${start ? 'M' : 'L'} ${x} ${60 - Math.min(point / ceiling, 1) * 58}`
  }).join(' ')
  const markerX = timeline?.marker == null ? null : (timeline.marker - timeline.start) * 240 / (timeline.end - timeline.start)
  const times = timeline
    ? [timeline.start, (timeline.start + timeline.end) / 2, timeline.end].map(timelineTime)
    : [t('{seconds} s', { seconds: '−30' }), t('{seconds} s', { seconds: '−15' }), t('Now')]
  return <section className="chart" aria-label={t('{title} history', { title })}>
    <div><strong>{title}</strong><p>{[total ? t('{done} of {total}', { done: value, total: formatBytes(total) }) : value, peak && t('at most {value}', { value: formatBytes(peak) })].filter(Boolean).join(', ')}</p></div>
    <div className="plot">
      <div className="plot-axis" aria-hidden><span>{axis(ceiling)} {unit === 'pages' ? t('pages') : unit}</span><span>{axis(ceiling / 2)}</span><span>0</span></div>
      <div>
        <svg viewBox="0 0 240 60" preserveAspectRatio="none" role="img" aria-label={t('{title}, {from} to {to}. {value}', { title, from: times[0], to: times[2], value })}>
          <path className="plot-grid" d="M0 1H240 M0 30H240 M0 59H240 M120 0V60" />
          <path className="plot-line" d={trace} />
          {markerX != null && <line className="plot-marker" x1={markerX} x2={markerX} y1="0" y2="60" />}
        </svg>
        <div className="plot-times" aria-hidden>{times.map((label, index) => <span key={index}>{label}</span>)}</div>
      </div>
    </div>
  </section>
}

function RuntimeMemoryDetails({ memory, title = t('CNF texture and descriptor memory') }: { memory: RuntimeMemory; title?: string }) {
  const mib = (value: number | null) => value == null ? '—' : `${value.toLocaleString(locale())} MiB`
  return <More summary={<>{title}{memory.atMs != null && `, ${timelineTime(memory.atMs)}`}</>}>
    <dl className="stats">
      {[
        [t('Texture heap mapped'), mib(memory.heapMib)],
        [t('Texture heap used'), mib(memory.heapTakenMib)],
        [t('Retained mip memory'), mib(memory.retainedMipMib)],
        [t('View shapes'), memory.viewsShapes?.toLocaleString(locale())],
        [t('View index entries'), memory.viewsIndex?.toLocaleString(locale())],
        [t('Ownerless views'), memory.viewsOwnerless?.toLocaleString(locale())],
        [t('Free view slots'), memory.viewsFree?.toLocaleString(locale())],
        ...([
          [t('Mip cache hits'), memory.mipsHit],
          [t('Mip cache misses'), memory.mipsMiss],
          [t('Mip drops'), memory.mipsDrop],
          [t('MiB dropped'), memory.mipsDropMib],
          [t('MiB loaded'), memory.mipsLoadMib],
          [t('Mip quarantine count'), memory.mipsQuarantine],
        ] as const).filter(([, value]) => value != null).map(([label, value]) => [label, value?.toLocaleString(locale())]),
      ].map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value ?? '—'}</dd></div>)}
    </dl>
  </More>
}

function SessionTimeline({ metrics, trace, liveSidecar = false }: { metrics: Metrics; trace: SessionTrace; liveSidecar?: boolean }) {
  const [picked, setPicked] = useState('')
  const hitch = picked === '' ? undefined : trace.hitches[Number(picked)]
  const samples = trace.samples
  const start = hitch ? Math.max(0, hitch.atMs - 15_000) : samples[0]?.atMs ?? 0
  const end = hitch ? hitch.atMs + 15_000 : Math.max(start + 5_000, samples.at(-1)?.atMs ?? 0)
  const visible = samples.filter(sample => sample.atMs >= start && sample.atMs <= end)
  const closest = hitch ? visible.reduce<(typeof visible)[number] | undefined>((best, sample) =>
    !best || Math.abs(sample.atMs - hitch.atMs) < Math.abs(best.atMs - hitch.atMs) ? sample : best, undefined)
    : visible.at(-1)
  const nearby = closest && (!hitch || Math.abs(closest.atMs - hitch.atMs) <= 5_000) ? closest : undefined
  const timeline = { times: visible.map(sample => sample.atMs), start, end, marker: hitch?.atMs }
  const peaks = metrics.peaks
  const totals = metrics.sidecar
  const memory = nearby?.runtimeMemory ?? (!hitch ? metrics.runtimeMemory : null)
  return <div className="timeline">
    <dl className="live-numbers">
      {[
        [metrics.periodicFps ? t('Average, as the runtime reports') : t('Average'), metric(metrics.realFps, 'FPS')],
        [t('1% low'), metric(metrics.frameStats.lowOne, 'FPS')], [t('0.1% low'), metric(metrics.frameStats.lowTenth, 'FPS')],
        [t('Stutters'), metrics.totalHitches ?? metrics.frameStats.hitches ?? '—'],
      ].map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
    </dl>
    <div className="section-title"><h3>{t('Session timeline')}</h3>
      {trace.hitches.length > 0 && <Select label={t('Inspect a stutter')} value={picked} onChange={setPicked} options={[
        { value: '', label: t('Entire recorded window') },
        ...trace.hitches.map((event, index) => ({ value: String(index), label: `${timelineTime(event.atMs)}.${String(event.atMs % 1000).padStart(3, '0')}, ${metric(event.frameUs / 1000, 'ms')}` })),
      ]} />}
    </div>
    <p className="text">
      {hitch ? nearby ? t('Nearest sample at {time} ({seconds} s from the stutter).', { time: timelineTime(nearby.atMs), seconds: (Math.abs(nearby.atMs - hitch.atMs) / 1000).toFixed(1) }) : t('Nothing was sampled within five seconds of this stutter.')
        : trace.hitches.length ? t('Choose a stutter to look at the 30 seconds around it.') : liveSidecar || totals ? t('Sidecar reports only count stutters. Sessions of the launcher with the time of every picture can show each one.') : t('No single stutters were recorded.')}
    </p>
    <dl className="stats">
      {[
        [t('Peak memory of the game'), formatBytes(peaks.ramBytes)], [t('Peak graphics memory, sampled'), formatBytes(peaks.vramBytes)],
        [t('Peak shared graphics memory (GTT)'), formatBytes(peaks.gttBytes)],
        // What was measured at one moment says nothing about all of them.
        ...(!hitch && !liveSidecar ? [] : [
          [t('Free memory'), formatBytes(nearby?.hostAvailable)],
          [t('FPS then'), metric(nearby?.realFps)], [t('Generated FPS then, measured'), metric(nearby?.generatedFps)],
          [t('Swap in and out since the sample before'), swapPages(nearby?.swapInPages, nearby?.swapOutPages) == null ? '—' : t('{in} and {out} pages', { in: nearby?.swapInPages, out: nearby?.swapOutPages })],
          [t('Memory pressure (PSI some, 10 s)'), metric(nearby?.hostPsiSome, '%')],
        ]),
        ...(nearby?.pssBytes == null ? [] : [[t('Process PSS'), formatBytes(nearby.pssBytes)]]),
        ...(nearby?.privateDirtyBytes == null ? [] : [[t('Process private dirty'), formatBytes(nearby.privateDirtyBytes)]]),
        ...(nearby?.scopeAnonBytes == null ? [] : [[t('Scope anonymous'), formatBytes(nearby.scopeAnonBytes)]]),
        ...(nearby?.scopeFileBytes == null ? [] : [[t('Scope file-backed'), formatBytes(nearby.scopeFileBytes)]]),
      ].map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
    </dl>
    <div className="charts">
      <MetricChart title={t('Frame time')} points={visible.map(p => p.frameMs)} unit="ms" timeline={timeline} value={metric(nearby?.frameMs, 'ms')} />
      <MetricChart title={t('CPU preparation')} points={visible.map(p => p.cpuPrepMs)} unit="ms" timeline={timeline} value={metric(nearby?.cpuPrepMs, 'ms')} />
      <MetricChart title={t('Memory of the game')} points={visible.map(p => p.ramBytes)} unit="GiB" timeline={timeline} value={formatBytes(nearby?.ramBytes)} />
      <MetricChart title={t('Graphics memory')} points={visible.map(p => p.vramBytes)} unit="GiB" timeline={timeline} value={formatBytes(nearby?.vramBytes)} />
      <MetricChart title={t('Shared graphics memory (GTT)')} points={visible.map(p => p.gttBytes)} unit="GiB" timeline={timeline} value={formatBytes(nearby?.gttBytes)} />
      <MetricChart title={t('Memory pressure (PSI full)')} points={visible.map(p => p.hostPsiFull)} unit="%" timeline={timeline} value={metric(nearby?.hostPsiFull, '%')} />
      <MetricChart title={t('Swap, in and out')} points={visible.map(p => swapPages(p.swapInPages, p.swapOutPages))} unit="pages"
        timeline={timeline} value={metric(swapPages(nearby?.swapInPages, nearby?.swapOutPages), t('pages'))} />
    </div>
    {totals && <More summary={t('CNF sidecar report')}>
      <dl className="stats">
        {[
          [metrics.periodicFps ? t('Median real FPS, meter') : t('Real FPS, frame intervals'), metric(metrics.realFps)],
          [t('1% low'), metric(metrics.frameStats.lowOne, 'FPS')], [t('0.1% low'), metric(metrics.frameStats.lowTenth, 'FPS')],
          [t('Hitches ≥50 ms'), metrics.totalHitches ?? '—'],
          [t('Hitches ≥100 ms'), totals.hitches100Ms ?? '—'],
          ...(['p50Ms', 'p95Ms', 'p99Ms', 'p999Ms'] as const).map((key, index) =>
            [t('{percentile} frame time', { percentile: (['P50', 'P95', 'P99', 'P99.9'] as const)[index] }), metric(totals[key], 'ms')]),
          [t('Minimum meter FPS'), metric(totals.minMeterFps)],
          [t('Peak CPU preparation'), metric(totals.maxPrepMs, 'ms')], [t('Peak reported GPU wait'), metric(totals.maxGpuMs, 'ms')],
          [t('Minimum available RAM'), formatBytes(totals.minAvailableBytes)],
          [t('Total swap in / out'), swapPages(totals.swapInPages, totals.swapOutPages) == null ? '—' : t('{in} / {out} pages', { in: totals.swapInPages, out: totals.swapOutPages })],
        ].map(([label, value]) => <div key={label}><dt>{label}</dt><dd>{value}</dd></div>)}
      </dl>
    </More>}
    {memory && <RuntimeMemoryDetails memory={memory} />}
    {totals?.peakRuntimeMemory && <RuntimeMemoryDetails memory={totals.peakRuntimeMemory} title={t('Peak texture and descriptor counters')} />}
  </div>
}

function CnfSidecarPanel({ pending, onImported, run }: {pending: boolean; onImported: (history: Session[]) => void; run: Run}) {
  const [sources, setSources] = useState<CnfSource[] | null>(null)
  const [id, setId] = useState('')
  const [snapshot, setSnapshot] = useState<CnfSnapshot>()
  const [problem, setProblem] = useState('')
  const complete = snapshot?.complete ?? false
  useEffect(() => {
    if (!id || complete) return
    let active = true
    const end = repeat(async () => {
      try {
        const next = await api.cnfSnapshot(id)
        if (active) { setSnapshot(next); setProblem('') }
      } catch (error) {
        if (active) setProblem(String(error))
      }
      return 5000
    })
    return () => { active = false; end() }
  }, [id, complete])
  return <Section title={t('CNF sessions started without the launcher')} aside={<Button size="sm" variant="secondary" disabled={pending} onClick={() => void run(async () => setSources(await api.cnfSources()))}>
      <RefreshCw /> {sources === null ? t('Find sidecar sessions') : t('Refresh')}
    </Button>}>
    {sources?.length === 0 && <p className="text">{t('No v1.1.8-stream sidecar files found.')}</p>}
    {!!sources?.length && <div className="actions">
      <Select label={t('CNF sidecar session')} value={id} placeholder={t('Choose a session')} onChange={id => { setSnapshot(undefined); setProblem(''); setId(id) }}
        options={sources.map(source => ({ value: source.id, label: `${source.mode}, ${source.id.slice(-15)}`, note: source.completed && t('Report available') }))} />
      {snapshot?.complete && <Button size="sm" variant="secondary" disabled={pending || !snapshot.trace.samples.length}
        onClick={() => void run(async () => onImported(await api.importCnf(id)), t('CNF sidecar saved to session history'))}>{t('Add to history')}</Button>}
    </div>}
    {problem && <Notice error>{problem}</Notice>}
    {snapshot && <>
      <p className="text">{snapshot.complete ? t('Completed sidecar report') : t('Live CSV preview, refreshes every five seconds')}</p>
      <SessionTimeline key={id} metrics={snapshot.metrics} trace={snapshot.trace} liveSidecar={!snapshot.complete} />
    </>}
  </Section>
}

type Direction = 'higher' | 'lower'
type CompareRow = { label: string; a: number | null | undefined; b: number | null | undefined; better: Direction; format: (value: number) => string }

const fps = (value: number) => `${value.toFixed(1)} FPS`
const ms = (value: number) => `${value.toFixed(1)} ms`
const count = (value: number) => value.toFixed(0)

function compareRows(a: Session, b: Session): CompareRow[] {
  const hitches = (session: Session) => session.metrics.totalHitches ?? session.metrics.frameStats.hitches
  return [
    { label: t('Average'), a: a.metrics.realFps, b: b.metrics.realFps, better: 'higher', format: fps },
    { label: t('Frame time'), a: a.metrics.frameMs, b: b.metrics.frameMs, better: 'lower', format: ms },
    { label: t('1% low'), a: a.metrics.frameStats.lowOne, b: b.metrics.frameStats.lowOne, better: 'higher', format: fps },
    { label: t('0.1% low'), a: a.metrics.frameStats.lowTenth, b: b.metrics.frameStats.lowTenth, better: 'higher', format: fps },
    { label: t('Stutters, 50 ms or longer'), a: hitches(a), b: hitches(b), better: 'lower', format: count },
    { label: t('CPU preparation'), a: a.metrics.cpuPrepMs, b: b.metrics.cpuPrepMs, better: 'lower', format: ms },
    { label: t('Peak memory of the game'), a: a.metrics.peaks.ramBytes, b: b.metrics.peaks.ramBytes, better: 'lower', format: formatBytes },
    { label: t('Peak graphics memory'), a: a.metrics.peaks.vramBytes, b: b.metrics.peaks.vramBytes, better: 'lower', format: formatBytes },
    { label: t('Peak shared graphics memory'), a: a.metrics.peaks.gttBytes, b: b.metrics.peaks.gttBytes, better: 'lower', format: formatBytes },
  ]
}

function comparisonCaveats(a: Session, b: Session) {
  const notes: string[] = []
  if (a.runtimeId !== b.runtimeId || a.revision !== b.revision) notes.push(t('Different runtime builds'))
  if (a.kind !== b.kind) notes.push(t('Different session types'))
  if (a.synthetic !== b.synthetic) notes.push(t('One session is synthetic'))
  if (Boolean(a.performanceProfile) !== Boolean(b.performanceProfile)) notes.push(t('Only one session used the performance power profile'))
  if ([a, b].some(session => session.outcome === 'Failed')) notes.push(t('A failed session can end before its numbers settle'))
  if ([a, b].some(session => session.seconds < 120)) notes.push(t('Sessions shorter than two minutes are noisy'))
  return notes
}

/** "+3 (+18%)". Values that round to zero carry no sign. */
function signedChange(row: CompareRow, delta: number, share: number | null) {
  const amount = row.format(Math.abs(delta))
  const zero = !/[1-9]/.test(amount)
  const value = `${zero ? '' : delta > 0 ? '+' : '−'}${amount}`
  if (share == null || !Number.isFinite(share)) return value
  const percent = Math.round(Math.abs(share) * 100)
  return `${value} (${percent === 0 ? '' : share > 0 ? '+' : '−'}${percent}%)`
}

function SessionComparison({ a, b }: { a: Session; b: Session }) {
  const rows = compareRows(a, b).filter(row => row.a != null || row.b != null)
  const caveats = comparisonCaveats(a, b)
  const label = (session: Session) => `${formatDate(session.started)}, ${duration(session.seconds)}`
  return <div className="compare">
    <table>
      <thead><tr><th scope="col">{t('Compared')}</th><th scope="col">A <small>{label(a)}</small></th><th scope="col">B <small>{label(b)}</small></th><th scope="col">{t('Change')}</th></tr></thead>
      <tbody>
        <tr><th scope="row">{t('Runtime')}</th><td>{a.runtime}</td><td>{b.runtime}</td><td>{a.runtimeId === b.runtimeId && a.revision === b.revision ? t('Same') : t('Differs')}</td></tr>
        <tr><th scope="row">{t('Graphics')}</th><td>{a.graphicsMode}</td><td>{b.graphicsMode}</td><td>{a.graphicsMode === b.graphicsMode ? t('Same') : t('Differs')}</td></tr>
        {rows.map(row => {
          const delta = row.a != null && row.b != null ? row.b - row.a : null
          const share = delta != null && row.a ? delta / Math.abs(row.a) : null
          const tone = delta == null || Math.abs(share ?? 0) < 0.02 ? '' : (delta > 0) === (row.better === 'higher') ? 'good' : 'bad'
          return <tr key={row.label}><th scope="row">{row.label}</th>
            <td>{row.a == null ? '—' : row.format(row.a)}</td>
            <td>{row.b == null ? '—' : row.format(row.b)}</td>
            <td className={tone}>{delta == null ? '—' : signedChange(row, delta, share)}</td>
          </tr>
        })}
      </tbody>
    </table>
    <p className="text">{[...caveats, t('What happens in the game differs between sessions')].join('. ')}.</p>
  </div>
}

const kindNames: Partial<Record<string, string>> = { Play: t('Play'), DiagnosticPlay: t('Diagnostic Play'), Record: t('Recording'), Capture: t('Capture'), PrepareShaders: t('Prepare shaders') }

function Sessions({ at, history, pending, run }: { at?: string | null; history: Session[]; pending: boolean; run: Run }) {
  const [comparison, setComparison] = useState<string[]>([])
  const [exported, setExported] = useState('')
  const [timeline, setTimeline] = useState<{id: string; trace: SessionTrace}>()
  const [log, setLog] = useState<Session | null>(null)
  const [preview, setPreview] = useState<{ session: Session; text: string } | null>(null)
  const [copied, setCopied] = useState(false)
  const previewRef = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const dialog = previewRef.current
    if (preview && dialog && !dialog.open) dialog.showModal()
  }, [preview])
  const show = (id: string) => run(async () => {
    const trace = await api.trace(id)
    if (trace) setTimeline({ id, trace })
  })
  const opened = useRef<HTMLDivElement>(null)
  useEffect(() => {
    opened.current?.scrollIntoView({ block: 'start' })
    if (history.some(session => session.id === at && session.hasTrace)) void show(at!)
    // Only when the page opens.
  }, [])
  const selected = history.filter(session => comparison.includes(session.id)).sort((x, y) => x.started - y.started)
  return <Section title={t('Session history')} aside={history.length > 1 && <p>{t('Select two sessions to compare')}</p>}>
    {selected.length === 2 && <SessionComparison a={selected[0]} b={selected[1]} />}
    {exported && <Notice>{t('Report saved to {path}', { path: exported })}</Notice>}
    <div className="rows">{history.map(session => <div key={session.id} ref={session.id === at ? opened : undefined}><div className="row">
      <label className="check"><input type="checkbox" aria-label={t('Compare {name}', { name: `${session.runtime} ${formatDate(session.started)}` })}
        checked={comparison.includes(session.id)} onChange={event => setComparison(prev => event.target.checked
          ? [...prev.slice(-1), session.id] : prev.filter(id => id !== session.id))} />
        <span><strong>{session.runtime}</strong><small>{formatDate(session.started)}, {duration(session.seconds)}, {kindNames[session.kind] ?? session.kind}, {session.graphicsMode}</small>
          <small><span className={session.outcome === 'Failed' ? 'bad' : undefined}>{outcomeName(session.outcome)}</span>, {said(session.explanation ?? '') || (session.outcome === 'Failed' ? session.exitCode == null ? t('ended by a signal') : t('exit code {code}', { code: session.exitCode }) : metric(session.metrics.realFps, 'FPS'))}</small></span></label>
      <div className="actions">
      {session.hasLog && <Button size="sm" variant="secondary" onClick={() => setLog(session)}><Terminal /> {t('Log')}</Button>}
      {session.hasTrace && <Button size="sm" variant="secondary" aria-expanded={timeline?.id === session.id} disabled={pending}
        onClick={() => {
          if (timeline?.id === session.id) setTimeline(undefined)
          else void show(session.id)
        }}><Activity /> {t('Timeline')}</Button>}
      <Button size="sm" variant="secondary" disabled={pending} onClick={() => void run(async () => {
        const report = await api.diagnosticPreview(session.id)
        setPreview({ session, text: JSON.stringify(report, null, 2) })
      })}><Download /> {t('Export report')}</Button></div>
    </div>{timeline?.id === session.id && <SessionTimeline key={session.id} metrics={session.metrics} trace={timeline.trace} />}</div>)}</div>
    {!history.length && <Empty title={t('No sessions yet')}>{t('Every session you play is listed here with its numbers and its log.')}</Empty>}
    {log && <SessionLogDialog session={log} onClose={() => setLog(null)} />}
    {preview && <dialog ref={previewRef} className="dialog dialog-wide" aria-label={t('Diagnostic report preview')} onClose={() => setPreview(null)}>
      <div className="section-title"><h2>{t('Report preview')}</h2>
        <Button variant="quiet" size="icon" aria-label={t('Close preview')} onClick={() => previewRef.current?.close()}><X /></Button>
      </div>
      <p className="text">{t('Your home folder, configured runtime roots, username, hostname and user ID are redacted. Absolute paths outside those roots are not changed, so review them before sharing. Logs, environment variables and save contents are never included.')}</p>
      <pre className="log" tabIndex={0}>{preview.text}</pre>
      <p className="text">{rich("The report is saved as {file} in Pierhead's data directory. Copy it here to attach it to an issue.", { file: <code>reports/session-{preview.session.id}.json</code> })}</p>
      <div className="actions">
        <Button variant="secondary" onClick={() => {
          if (!navigator.clipboard) { setCopied(false); return }
          void navigator.clipboard.writeText(preview.text).then(() => setCopied(true)).catch(() => setCopied(false))
        }}><Copy /> {copied ? t('Copied') : t('Copy report')}</Button>
        <Button variant="quiet" onClick={() => previewRef.current?.close()}>{t('Cancel')}</Button>
        <Button disabled={pending} onClick={() => void run(async () => {
          const path = await api.export(preview.session.id)
          setExported(path)
          setPreview(null)
        }, t('Report exported'))}>{t('Save report')}</Button>
      </div>
    </dialog>}
  </Section>
}

// Benchmarks are for developers and stay in English.

function comparisonIssue(a: Benchmark, b: Benchmark) {
  if (a.id === b.id) return 'Choose two different runs.'
  if (a.suite !== b.suite) return 'CNF and Victory report frames differently. Compare runs within the same suite.'
  if (!a.valid || !b.valid || !a.fps || !b.fps) return 'Both runs need valid measurements.'
  const conditions = [
    ['workload', a.workload, b.workload], ['backend', a.backend, b.backend],
    ['pacing', a.pacing, b.pacing], ['profile', a.profile, b.profile],
    ['FPS source', a.source, b.source], ['executable', a.exeHash, b.exeHash],
    ['cache', a.cacheSet, b.cacheSet],
  ]
  const missing = conditions.filter(([, left, right]) => !left || !right).map(([label]) => label)
  if (missing.length) return `Run conditions are incomplete: ${missing.join(', ')}.`
  const changed = conditions.filter(([, left, right]) => left !== right).map(([label]) => label)
  if (!a.window || !b.window) return 'The measurement window is missing.'
  if (Math.abs(a.window - b.window) > 1) changed.push('measurement window')
  return changed.length ? `Run conditions differ: ${changed.join(', ')}.` : null
}

function Benchmarks({ pending, run, runtime, active, launchIssue, onLaunch, onStop }: {
  pending: boolean; run: Run; runtime?: Runtime; active: Session | null; launchIssue: boolean
  onLaunch: (kind: Kind) => void; onStop: () => void
}) {
  const [items, setItems] = useState<Benchmark[]>([])
  const [left, setLeft] = useState('')
  const [right, setRight] = useState('')
  const [suite, setSuite] = useState('All suites')
  const [error, setError] = useState('')
  const refresh = async () => setItems(await api.benchmarks())
  const executing = active?.kind === 'Benchmark'
  useEffect(() => { void refresh().catch(error => setError(String(error))) }, [executing])
  const visible = items.filter(item => suite === 'All suites' || item.suite === suite)
  const a = items.find(item => item.id === left)
  const b = items.find(item => item.id === right)
  const warning = a && b ? comparisonIssue(a, b) : null
  return <>
    <Section title="Benchmark session" aside={executing
      ? <Button size="sm" variant="secondary" disabled={pending || active?.outcome === 'Stopping'} onClick={onStop}>Cancel benchmark</Button>
      : <Button size="sm" disabled={pending || launchIssue || Boolean(active) || !runtime?.benchmark} onClick={() => onLaunch('Benchmark')}>Run benchmark</Button>}>
      {executing ? <>
        <p className="text">{active?.progress?.phase ?? 'Starting benchmark'}</p>
        <progress aria-label="Benchmark progress" max={active?.progress?.total} value={active?.progress?.completed} />
      </> : <p className="text">{runtime?.benchmark ? 'Uses the selected runtime’s reviewed benchmark entry point.' : 'Benchmark execution needs an audited recipe for the selected runtime.'}</p>}
    </Section>
    <Section title="Saved benchmarks" aside={
        <div className="actions"><Select label="Benchmark suite" value={suite} onChange={suite => { setSuite(suite); setLeft(''); setRight('') }}
          options={['All suites', 'Victory', 'CNF'].map(value => ({ value, label: value }))} /><Button size="sm" variant="secondary" disabled={pending} onClick={() => void run(refresh)}><RefreshCw /> Refresh</Button></div>}>
      {error && <Notice error>{error}</Notice>}
      {visible.length > 0 && <div className="actions">{([[left, setLeft], [right, setRight]] as const).map(([value, set], index) =>
        <Select key={index} label={`Run ${index + 1}`} value={value} placeholder={`Run ${index + 1}`} onChange={set} options={visible.map(({ id }) => ({ value: id, label: id }))} />
      )}</div>}
      {warning && <Notice>{warning}</Notice>}
      {a && b && !warning && <BenchmarkChart a={a} b={b} />}
      <div className="rows">{visible.map(item => <Row key={item.id} title={item.variant || item.id}
        description={[item.suite, item.id, item.backend, item.pacing, item.source].filter(Boolean).join(', ')}>
        <div className="value"><strong>{metric(item.fps, 'FPS')}</strong><p>{item.valid ? `1% low ${metric(item.onePercentLow)}` : 'Partial or invalid run'}</p></div>
      </Row>)}</div>
      {!visible.length && <Empty title="No saved benchmark results" />}
    </Section>
  </>
}

function BenchmarkChart({ a, b }: { a: Benchmark; b: Benchmark }) {
  const metrics = [['Average', a.fps, b.fps], ['1% low', a.onePercentLow, b.onePercentLow],
    ['0.1% low', a.tenthPercentLow, b.tenthPercentLow]] as const
  const ceiling = Math.ceil(Math.max(a.fps ?? 0, b.fps ?? 0, a.onePercentLow ?? 0, b.onePercentLow ?? 0,
    a.tenthPercentLow ?? 0, b.tenthPercentLow ?? 0, 10) / 10) * 10
  return <figure className="bars">
    <figcaption>{a.workload}, {a.window?.toFixed(0)} s, FPS</figcaption>
    <div className="bars-key"><p>{a.variant}</p><p>{b.variant}</p></div>
    {metrics.map(([label, first, second]) => first != null || second != null ? <div key={label}>
      <strong>{label}</strong>
      {[first, second].map((value, i) => <div key={i} className="bar-line">
        <i style={{ width: `${(value ?? 0) * 100 / ceiling}%` }} /><p><span className="sr-only">{[a, b][i].variant}: </span>{metric(value)}</p>
      </div>)}
    </div> : null)}
    <div className="plot-times" aria-hidden><span>0</span><span>{ceiling / 2}</span><span>{ceiling}</span></div>
    {(a.hitches != null || b.hitches != null) && <p className="text">Hitches ≥50 ms, {a.hitches ?? '—'} / {b.hitches ?? '—'}</p>}
  </figure>
}

function Recordings({ pending, run, active, launchIssue, capture, recordable, runtime, onLaunch }: {
  pending: boolean; run: Run; active: Session | null; launchIssue: boolean; capture: boolean
  recordable: boolean; runtime?: Runtime; onLaunch: (kind: Kind) => void
}) {
  const [showArchived, setShowArchived] = useState(false)
  const cnf = runtime?.family === 'Cnf' || runtime?.family === 'Mock'
  const hotkey = runtime?.recordingHotkey ?? 'F9'
  const [items, setItems] = useState<Artifact[]>([])
  const [error, setError] = useState('')
  const refresh = async () => setItems(await api.artifacts())
  useEffect(() => { void refresh().catch(error => setError(String(error))) }, [])
  return <>
    <Section title={t('Recording')}>
      <div className="rows">
        {recordable && <Row title={cnf ? t('CNF input recording') : t('VIctory input recording')} description={t('Play with a copy of your saves. Press {key} during the session to start or stop recording.', { key: hotkey })}>
          <Button size="sm" variant="secondary" disabled={pending || launchIssue || Boolean(active)} onClick={() => onLaunch('Record')}><CircleDot /> {t('Start recording session')}</Button>
        </Row>}
        {capture && <Row title={t('RADV GPU capture')} description={t('Start a dedicated capture session with the audited SQTT driver. Captures add overhead.')}>
          {active?.kind === 'Capture' ? <Button size="sm" disabled={pending || active.outcome !== 'Running'} onClick={() => void run(api.capture, t('Capture requested'))}><Camera /> {t('Trigger capture')}</Button> :
            <Button size="sm" variant="secondary" disabled={pending || launchIssue || Boolean(active)} onClick={() => onLaunch('Capture')}><Camera /> {t('Start capture session')}</Button>}
        </Row>}
      </div>
      {!recordable && !capture && <p className="text">{t('This runtime cannot record with the graphics settings you chose.')}</p>}
    </Section>
    {runtime && <Section title={t('In-game controls')} aside={<p>{runtime.name}</p>}><div className="rows">
      {cnf ? <>
        <Row title={t('Graphics and runtime settings')}><kbd>F10</kbd></Row>
        <Row title={t('Performance overlay')} description={hotkey === 'F9' ? t('During a recording session, F9 starts or stops recording instead.') : t('Available while recording.')}><kbd>F9</kbd></Row>
        {hotkey !== 'F9' && <Row title={t('Input recording')}><kbd>{hotkey}</kbd></Row>}
      </> : <Row title={t('Input recording')} description={t('Wait for REC:ARMED, then toggle recording.')}><kbd>{hotkey}</kbd></Row>}
    </div></Section>}
    <Section title={t('Recorded files')} aside={<Button size="sm" variant="secondary" disabled={pending} onClick={() => void run(refresh)}><RefreshCw /> {t('Refresh')}</Button>}>
      {error && <Notice error>{error}</Notice>}
      <label className="check"><input type="checkbox" checked={showArchived} onChange={event => setShowArchived(event.target.checked)} /> {t('Show archived recordings')}</label>
      <div className="rows">{items.filter(item => showArchived || !item.archived).map(item => <Row key={item.id} title={item.name}
        description={[said(item.kind), formatDate(item.modified), formatBytes(item.bytes), item.archived && t('archived')].filter(Boolean).join(', ')}>
        <Button size="sm" variant="quiet" disabled={pending} onClick={() => void run(async () => {
          await api.archiveRecording(item.id, !item.archived)
          await refresh()
        })}>{item.archived ? t('Unarchive') : t('Archive')}</Button>
      </Row>)}</div>
      {!items.some(item => showArchived || !item.archived) && <Empty title={t('No recordings yet')} />}
    </Section>
  </>
}
