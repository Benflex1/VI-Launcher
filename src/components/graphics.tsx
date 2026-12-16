import { ChevronDown, Plus, RotateCcw, SlidersHorizontal, Star, Trash2 } from 'lucide-react'
import { useState } from 'react'
import type { Mode, Option, Runtime, Settings } from '@/lib/api'
import { Button } from './ui/button'
import { availablePresets, Empty, Header, resolvePreset, Row, Select } from './shared'

const modeFields = [
  ['output', 'Output resolution', 'Display output applied by the audited wrapper.'],
  ['upscaler', 'Upscaler', 'Reconstruction technology used by this build.'],
  ['quality', 'Quality mode', 'Sets the render scale in supported combinations.'],
  ['frameGeneration', 'Frame generation', 'Inserts intermediate frames. Diagnostics reports these separately.'],
] as const

/** An option's values with its default first: for an installed runtime that
 * is the choice that leaves the setting to the game. */
const byDefault = (option: Option) => Object.entries(option.values)
  .sort(([a], [b]) => Number(b === option.default) - Number(a === option.default))

/** Every change is saved right away by `change`. */
export function GraphicsPage({ runtime, running, draft, change, pending }: {
  runtime?: Runtime
  running: boolean
  draft?: Settings
  change: (settings: Settings) => void
  pending: boolean
}) {
  if (!runtime || !draft) return <><Header title="Graphics" /><Empty title="No runtime selected" /></>
  const mode = runtime.modes.find(candidate => candidate.id === draft.mode) ?? runtime.modes[0]
  const renderOption = (option: Option) => {
    return <Row key={option.id} title={option.label} description={option.description}>
      {option.requiresFrameGeneration && mode.frameGeneration === 'Off'
        ? <span className="row-value">Unavailable · frame generation off</span>
        : <Select aria-label={option.label} value={draft.options[option.id] ?? option.default} disabled={pending}
        onChange={event => change({ ...draft, preset: 'Custom', options: { ...draft.options, [option.id]: event.target.value } })}>
        {byDefault(option).map(([value, name]) => <option key={value} value={value}>{name}</option>)}
      </Select>}
    </Row>
  }
  const renderModeField = ([key, title, description]: typeof modeFields[number]) => {
        const compatible = runtime.modes.filter(candidate =>
          modeFields.every(([other]) => other === key || candidate[other] === mode[other]))
        const choices = [...new Set(compatible.map(candidate => candidate[key]))]
        const display = (value: string) => key === 'output' ? value.replace('x', ' × ') : value
        // An installed runtime's single mode leaves these to the runtime; its
        // own options, if any, are listed below instead.
        if (choices.length === 1 && choices[0] === 'Runtime default') return null
        return <Row key={key} title={title} description={description}>
          {choices.length > 1 ? <Select aria-label={title} value={mode[key]} disabled={pending} onChange={event => {
            const next = compatible.find(candidate => candidate[key] === event.target.value)
            if (next) change({ ...draft, preset: 'Custom', mode: next.id })
          }}>
            {choices.map(value => <option key={value} value={value}>{display(value)}</option>)}
          </Select> : <span className="row-value">{display(mode[key])}</span>}
        </Row>
  }
  const grouped = (id: string) => new Set(runtime.optionGroups.find(group => group.id === id)?.options ?? [])
  const displayOptions = runtime.options.filter(option => grouped('display').has(option.id))
  const renderingOptions = runtime.options.filter(option => grouped('rendering').has(option.id))
  const compatibilityOptions = runtime.options.filter(option => ![...displayOptions, ...renderingOptions].includes(option))
  const consoleProfile = runtime.options.find(option => option.id === 'console')
  const rayTracing = consoleProfile
    ? (draft.options.console ?? consoleProfile.default) === 'series-x'
      ? runtime.rayTracing ?? 'Xbox Series X console defaults'
      : 'Xbox Series S console defaults'
    : runtime.rayTracing
  return <>
    <Header title="Graphics" description={`${runtime.name} · changes are saved automatically`} />
    <section className="panel padded">
      <div className="section-title"><h2><SlidersHorizontal size={18} /> Graphics preset</h2>
        <div className="actions">
          {runtime.presets.Recommended && <Button variant="ghost" size="sm" disabled={pending || draft.preset === 'Recommended'}
            onClick={() => change(resolvePreset(runtime, draft, 'Recommended'))}><RotateCcw /> Reset to recommended</Button>}
        </div>
      </div>
      <div className="segmented" aria-label="Graphics preset">
        {availablePresets(runtime).map(preset => <button key={preset} type="button" disabled={pending}
          className={preset === 'Recommended' ? 'recommended-preset' : undefined} aria-pressed={draft.preset === preset}
          onClick={() => change(resolvePreset(runtime, draft, preset))}>{preset === 'Recommended' && <Star size={14} />}{preset}</button>)}
      </div>
      <p className="panel-note">{running ? 'Changes apply when the game is started again.' : draft.preset === 'Recommended' ? (runtime.optIn ? 'Experimental configuration with detailed frame timing.' : 'The recommended configuration for this runtime. Changes apply on the next launch.') : 'Changes apply on the next launch. Available choices depend on the current combination.'}</p>
    </section>
    <section className="panel setting-list" aria-label="Display">
      <h2 className="setting-heading">Display and timing</h2>
      {renderModeField(modeFields[0])}
      <Row title="Effective resolution" description="Output size and estimated internal render size for this preset.">
        <span className="row-value">{mode.output.replace('x', ' × ')} output · {mode.internal} internal</span>
      </Row>
      {displayOptions.map(renderOption)}
    </section>
    <section className="panel setting-list" aria-label="Rendering">
      <h2 className="setting-heading">Rendering and upscaling</h2>
      {modeFields.filter(([key]) => key !== 'output').map(renderModeField)}
      {renderingOptions.map(renderOption)}
      {rayTracing && <Row title="Ray tracing" description={consoleProfile ? 'Follows the console profile and its in-game settings.' : 'Fixed by this build.'}>
        <span className="row-value">{rayTracing}</span>
      </Row>}
    </section>
    {compatibilityOptions.length > 0 && <details className="panel advanced">
      <summary>{runtime.optionGroups.find(group => group.id === 'compatibility')?.label ?? 'Memory and compatibility'} <ChevronDown size={16} /></summary>
      <div className="setting-list">{runtime.retainedMipsMib != null && <Row title="Retained mip budget" description="Fixed for the reviewed streaming candidate.">
        <span className="row-value">{runtime.retainedMipsMib.toLocaleString()} MiB</span>
      </Row>}{compatibilityOptions.map(renderOption)}</div>
    </details>}
    <EnvironmentPanel env={draft.env ?? {}} pending={pending} change={env => change({ ...draft, env })} />
  </>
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
