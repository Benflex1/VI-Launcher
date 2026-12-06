import { ChevronDown, Save, SlidersHorizontal } from 'lucide-react'
import type { Mode, Option, Runtime, Settings } from '@/lib/api'
import { Button } from './ui/button'
import { Empty, Header, presets, resolvePreset, Row, Select } from './shared'

const modeFields = [
  ['output', 'Output resolution', 'Display output applied by the audited wrapper.'],
  ['upscaler', 'Upscaler', 'Reconstruction technology used by this build.'],
  ['quality', 'Quality mode', 'Sets the render scale in supported combinations.'],
  ['frameGeneration', 'Frame generation', 'Inserts intermediate frames. Diagnostics reports these separately.'],
] as const

export function GraphicsPage({ runtime, draft, change, save, dirty, pending }: {
  runtime?: Runtime
  draft?: Settings
  change: (settings: Settings) => void
  save: () => void
  dirty: boolean
  pending: boolean
}) {
  if (!runtime || !draft) return <><Header title="Graphics" /><Empty title="No runtime selected" /></>
  const mode = runtime.modes.find(candidate => candidate.id === draft.mode) ?? runtime.modes[0]
  const setModeField = (field: keyof Mode, value: string) => {
    const score = (candidate: Mode) => modeFields.filter(([key]) => key !== field && candidate[key] === mode[key]).length
    const next = runtime.modes.filter(candidate => candidate[field] === value)
      .sort((a, b) => score(b) - score(a))[0]
    if (next) change({ ...draft, preset: 'Custom', mode: next.id })
  }
  const renderOption = (option: Option) => {
    const disabled = option.requiresFrameGeneration && mode.frameGeneration === 'Off'
    return <Row key={option.id} title={option.label} description={option.description}>
      <Select aria-label={option.label} value={draft.options[option.id] ?? option.default} disabled={disabled}
        onChange={event => change({ ...draft, preset: 'Custom', options: { ...draft.options, [option.id]: event.target.value } })}>
        {Object.entries(option.values).map(([value, name]) => <option key={value} value={value}>{name}</option>)}
      </Select>
    </Row>
  }
  return <>
    <Header title="Graphics" description={runtime.name} actions={
      <Button onClick={save} disabled={!dirty || pending}><Save /> Save settings</Button>
    } />
    <section className="panel padded">
      <div className="section-title"><h2><SlidersHorizontal size={18} /> Graphics preset</h2>{dirty && <span className="attention">Unsaved changes</span>}</div>
      <div className="segmented" aria-label="Graphics preset">
        {presets.map(preset => <button key={preset} type="button" aria-pressed={draft.preset === preset}
          onClick={() => change(resolvePreset(runtime, draft, preset))}>{preset}</button>)}
      </div>
      <p className="panel-note">The available combinations come from this runtime’s audited wrapper.</p>
    </section>
    <section className="panel setting-list" aria-label="Display and rendering">
      {modeFields.map(([key, title, description]) => {
        const choices = [...new Set(runtime.modes.map(candidate => candidate[key]))]
        const display = (value: string) => key === 'output' ? value.replace('x', ' × ') : value
        return <Row key={key} title={title} description={description}>
          {choices.length > 1 ? <Select aria-label={title} value={mode[key]} onChange={event => setModeField(key, event.target.value)}>
            {choices.map(value => <option key={value} value={value}>{display(value)}</option>)}
          </Select> : <span className="row-value">{display(mode[key])}</span>}
        </Row>
      })}
      <Row title="Internal resolution" description="Approximate render size derived from the selected quality mode."><span className="row-value">{mode.internal}</span></Row>
      {runtime.rayTracing && <Row title="Ray tracing" description="Fixed by this build."><span className="row-value">{runtime.rayTracing}</span></Row>}
      {runtime.options.filter(option => !option.advanced).map(renderOption)}
    </section>
    {runtime.options.some(option => option.advanced) && <details className="panel advanced">
      <summary>Advanced & experimental <ChevronDown size={16} /></summary>
      <div className="setting-list">{runtime.options.filter(option => option.advanced).map(renderOption)}</div>
    </details>}
  </>
}
