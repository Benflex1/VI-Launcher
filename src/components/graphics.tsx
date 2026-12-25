import { ChevronDown, Plus, RotateCcw, SlidersHorizontal, Star, Trash2, Undo2 } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import type { Runtime, Settings } from '@/lib/api'
import { availablePresets, changedFrom, currentMode, list, modeControl, optionControl, presetNote, resolvePreset, size, type Control } from '@/lib/graphics'
import { Button } from './ui/button'
import { Empty, Header, Row, Select } from './shared'

/** Every change is saved right away by `change`. */
export function GraphicsPage({ runtime, running, draft, change, undo, pending }: {
  runtime?: Runtime
  running: boolean
  draft?: Settings
  change: (settings: Settings) => void
  /** Takes the last change back, if there is one. */
  undo?: () => void
  pending: boolean
}) {
  if (!runtime || !draft) return <><Header title="Graphics" /><Empty title="No runtime selected" /></>
  const mode = currentMode(runtime, draft)
  const row = (control: Control | null) => control && <Row key={control.id} title={control.label} description={control.description}>
    {control.unavailable ? <span className="row-value">{control.unavailable}</span>
      : control.choices.length > 1 ? <ControlSelect control={control} disabled={pending} change={change} />
        : <span className="row-value">{control.choices[0]?.label}</span>}
  </Row>
  const options = (chosen: typeof runtime.options) => chosen.map(option => row(optionControl(runtime, draft, option)))
  const grouped = (id: string) => new Set(runtime.optionGroups.find(group => group.id === id)?.options ?? [])
  const displayOptions = runtime.options.filter(option => grouped('display').has(option.id))
  const renderingOptions = runtime.options.filter(option => grouped('rendering').has(option.id))
  const networkOptions = runtime.options.filter(option => grouped('network').has(option.id))
  const compatibilityOptions = runtime.options.filter(option => ![...displayOptions, ...renderingOptions, ...networkOptions].includes(option))
  const consoleProfile = runtime.options.find(option => option.id === 'console')
  const rayTracing = consoleProfile
    ? (draft.options.console ?? consoleProfile.default) === 'series-x'
      ? runtime.rayTracing ?? 'Xbox Series X console defaults'
      : 'Xbox Series S console defaults'
    : runtime.rayTracing
  return <>
    <Header title="Graphics" description={`${runtime.name} · changes are saved automatically`} />
    <section className="panel padded">
      <div className="section-title"><h2><SlidersHorizontal size={18} /> Graphics preset</h2></div>
      <div className="presets" role="group" aria-label="Graphics preset">
        {availablePresets(runtime, draft.preset).map(preset => <button key={preset} type="button" disabled={pending}
          aria-label={preset} aria-describedby={`preset-${preset}`} aria-pressed={draft.preset === preset}
          onClick={() => { if (preset !== draft.preset) change(resolvePreset(runtime, draft, preset)) }}>
          <strong>{preset === 'Recommended' && <Star size={14} />}{preset}</strong>
          <span id={`preset-${preset}`}>{presetNote(runtime, preset)}</span>
        </button>)}
      </div>
      <PresetState runtime={runtime} settings={draft} disabled={pending} change={change} undo={undo}>
        {running ? 'Changes apply when the game is started again.' : 'Changes apply on the next launch.'}
        {runtime.optIn && draft.preset === 'Recommended' && ' This is an experimental configuration with detailed frame timing.'}
      </PresetState>
    </section>
    <section className="panel setting-list" aria-label="Display">
      <h2 className="setting-heading">Display and timing</h2>
      {row(modeControl(runtime, draft, 'output'))}
      {/\d/.test(mode.output) && <Row title="Effective resolution" description="Output size and estimated internal render size for this preset.">
        <span className="row-value">{size(mode.output)} output · {mode.internal} internal</span>
      </Row>}
      {options(displayOptions)}
    </section>
    <section className="panel setting-list" aria-label="Rendering">
      <h2 className="setting-heading">Rendering and upscaling</h2>
      {(['upscaler', 'quality', 'frameGeneration'] as const).map(field => row(modeControl(runtime, draft, field)))}
      {options(renderingOptions)}
      {rayTracing && <Row title="Ray tracing" description={consoleProfile ? 'Follows the console profile and its in-game settings.' : 'Fixed by this build.'}>
        <span className="row-value">{rayTracing}</span>
      </Row>}
    </section>
    {networkOptions.length > 0 && <section className="panel setting-list" aria-label="Network">
      <h2 className="setting-heading">Network</h2>
      {options(networkOptions)}
    </section>}
    {compatibilityOptions.length > 0 && <details className="panel advanced">
      <summary>{runtime.optionGroups.find(group => group.id === 'compatibility')?.label ?? 'Memory and compatibility'} <ChevronDown size={16} /></summary>
      <div className="setting-list">{runtime.retainedMipsMib != null && <Row title="Retained mip budget" description="Fixed for the reviewed streaming candidate.">
        <span className="row-value">{runtime.retainedMipsMib.toLocaleString()} MiB</span>
      </Row>}{options(compatibilityOptions)}</div>
    </details>}
    <EnvironmentPanel env={draft.env ?? {}} pending={pending} change={env => change({ ...draft, env })} />
  </>
}

export function ControlSelect({ control, disabled, change }: {
  control: Control; disabled?: boolean; change: (settings: Settings) => void
}) {
  return <Select aria-label={control.label} value={control.value}
    disabled={disabled || control.choices.length < 2 || control.unavailable !== undefined}
    onChange={event => {
      const choice = control.choices.find(choice => choice.value === event.target.value)
      if (choice) change(choice.settings)
    }}>
    {control.choices.map(({ value, label }) => <option key={value} value={value}>{label}</option>)}
  </Select>
}

/** Says what was changed from which preset, with the ways back. Otherwise it
 * shows `children`. The Graphics page and Play share it. */
export function PresetState({ runtime, settings, disabled, change, undo, children }: {
  runtime: Runtime; settings: Settings; disabled?: boolean
  change: (settings: Settings) => void; undo?: () => void; children: ReactNode
}) {
  const changed = changedFrom(runtime, settings)
  return <div className="preset-state">
    <p role="status">{changed ? <><b>Changed from {changed.preset}</b> {list(changed.changes)}</> : children}</p>
    <div className="actions">
      {undo && <Button variant="ghost" size="sm" disabled={disabled} onClick={undo}><Undo2 /> Undo</Button>}
      {changed && <Button variant="ghost" size="sm" disabled={disabled}
        onClick={() => change(resolvePreset(runtime, settings, changed.preset))}><RotateCcw /> Reset to {changed.preset}</Button>}
    </div>
  </div>
}

const envName = /^[A-Za-z_][A-Za-z0-9_]*$/

/** The user's own environment variables for this runtime. The launcher
 * refuses reserved names and names an option already sets. */
function EnvironmentPanel({ env, pending, change }: {
  env: Record<string, string>
  pending: boolean
  change: (env: Record<string, string>) => void
}) {
  const [name, setName] = useState('')
  const [value, setValue] = useState('')
  const entries = Object.entries(env)
  const trimmed = name.trim()
  const add = () => {
    change({ ...env, [trimmed]: value })
    setName('')
    setValue('')
  }
  return <details className="panel advanced" open={entries.length > 0}>
    <summary>Environment variables{entries.length > 0 ? ` (${entries.length})` : ''} <ChevronDown size={16} /></summary>
    <p className="panel-note flow">Passed to this runtime on every Play. Use them for runtime settings the launcher does not offer. Variables the launcher or an option above sets cannot be overridden here.</p>
    <div className="setting-list">
      {entries.map(([key, current]) => <Row key={key} title={key} description={current || 'Empty value'}>
        <Button size="sm" variant="ghost" disabled={pending} aria-label={`Remove ${key}`}
          onClick={() => change(Object.fromEntries(entries.filter(([other]) => other !== key)))}><Trash2 /></Button>
      </Row>)}
      <Row title="Add a variable" description="A name of letters, digits and '_', and its value. An existing name is replaced.">
        <span className="actions">
          <input className="text-input mono" aria-label="Variable name" placeholder="NAME" value={name} onChange={event => setName(event.target.value)} />
          <input className="text-input mono" aria-label="Variable value" placeholder="value" value={value} onChange={event => setValue(event.target.value)} />
          <Button size="sm" disabled={pending || !envName.test(trimmed)} onClick={add}><Plus /> Add</Button>
        </span>
      </Row>
    </div>
  </details>
}
