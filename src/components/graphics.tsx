import { Plus, RotateCcw, Trash2, Undo2 } from 'lucide-react'
import { useState } from 'react'
import type { Runtime, Settings } from '@/lib/api'
import { availablePresets, changedFrom, currentMode, modeControl, optionControl, presetName, presetNote, resolvePreset, size, type Control } from '@/lib/graphics'
import { Button } from './ui/button'
import { Select } from './ui/menu'
import { Empty, More, Page, Row, Section } from './shared'
import { listing, locale, said, t } from '@/lib/language'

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
  if (!runtime || !draft) return <Page title={t('Graphics')}><Empty title={t('No runtime selected')} /></Page>
  const mode = currentMode(runtime, draft)
  const row = (control: Control | null) => control && <Row key={control.id} title={control.label} description={control.description}>
    {control.unavailable ? <div className="value">{control.unavailable}</div>
      : control.choices.length > 1 ? <ControlSelect control={control} disabled={pending} change={change} />
        : <div className="value">{control.choices[0]?.label}</div>}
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
      ? runtime.rayTracing ?? t('Xbox Series X console defaults')
      : t('Xbox Series S console defaults')
    : runtime.rayTracing
  const display = [
    row(modeControl(runtime, draft, 'output')),
    /\d/.test(mode.output) && <Row key="effective" title={t('Effective resolution')} description={t('Output size and estimated internal render size for this preset.')}>
      <div className="value">{t('{output} output, {internal} internal', { output: size(mode.output), internal: mode.internal })}</div>
    </Row>,
    ...options(displayOptions),
  ].filter(Boolean)
  const rendering = [
    ...(['upscaler', 'quality', 'frameGeneration'] as const).map(field => row(modeControl(runtime, draft, field))),
    ...options(renderingOptions),
    rayTracing && <Row key="ray-tracing" title={t('Ray tracing')} description={consoleProfile ? t('Follows the console profile and its in-game settings.') : t('Fixed by this build.')}>
      <div className="value">{rayTracing}</div>
    </Row>,
  ].filter(Boolean)
  return <Page title={t('Graphics')}>
    <Section label={t('Preset')}>
      <p className="text">{running ? t('For {runtime}. Your changes are saved automatically and apply when the game is started again.', { runtime: runtime.name })
        : t('For {runtime}. Your changes are saved automatically.', { runtime: runtime.name })}
        {runtime.optIn && draft.preset === 'Recommended' && ` ${t('This is an experimental configuration with detailed frame timing.')}`}</p>
      <div className="presets" role="group" aria-label={t('Graphics preset')}>
        {availablePresets(runtime, draft.preset).map(preset => <button key={preset} type="button" disabled={pending}
          aria-label={presetName(preset)} aria-describedby={`preset-${preset}`} aria-pressed={draft.preset === preset}
          onClick={() => { if (preset !== draft.preset) change(resolvePreset(runtime, draft, preset)) }}>
          <strong>{presetName(preset)}</strong>
          <span id={`preset-${preset}`}>{presetNote(runtime, preset)}</span>
        </button>)}
      </div>
      <PresetState runtime={runtime} settings={draft} disabled={pending} change={change} undo={undo} />
    </Section>
    {display.length > 0 && <Section title={t('Display and timing')}><div className="rows">{display}</div></Section>}
    {rendering.length > 0 && <Section title={t('Rendering and upscaling')}><div className="rows">{rendering}</div></Section>}
    {networkOptions.length > 0 && <Section title={t('Network')}><div className="rows">{options(networkOptions)}</div></Section>}
    <Section label={t('More settings')}>
      {compatibilityOptions.length > 0 && <More summary={said(runtime.optionGroups.find(group => group.id === 'compatibility')?.label ?? '') || t('Memory and compatibility')}>
        <div className="rows">{runtime.retainedMipsMib != null && <Row title={t('Retained mip budget')} description={t('Fixed for the reviewed streaming candidate.')}>
          <div className="value">{runtime.retainedMipsMib.toLocaleString(locale())} MiB</div>
        </Row>}{options(compatibilityOptions)}</div>
      </More>}
      <Environment env={draft.env ?? {}} pending={pending} change={env => change({ ...draft, env })} />
    </Section>
  </Page>
}

export function ControlSelect({ control, disabled, change }: {
  control: Control; disabled?: boolean; change: (settings: Settings) => void
}) {
  return <Select label={control.label} value={control.value} options={control.choices}
    disabled={disabled || control.choices.length < 2 || control.unavailable !== undefined}
    onChange={value => {
      const choice = control.choices.find(choice => choice.value === value)
      if (choice) change(choice.settings)
    }} />
}

/** Says what was changed from which preset, with the ways back. The Graphics
 * page and Play share it. */
export function PresetState({ runtime, settings, disabled, change, undo }: {
  runtime: Runtime; settings: Settings; disabled?: boolean
  change: (settings: Settings) => void; undo?: () => void
}) {
  const changed = changedFrom(runtime, settings)
  if (!changed && !undo) return null
  return <div className="preset-state">
    <p role="status">{changed ? <><b>{t('Changed from {preset}', { preset: presetName(changed.preset) })}</b> {listing(changed.changes)}</> : t('Your change is saved.')}</p>
    <div className="actions">
      {undo && <Button variant="quiet" size="sm" disabled={disabled} onClick={undo}><Undo2 /> {t('Undo')}</Button>}
      {changed && <Button variant="quiet" size="sm" disabled={disabled}
        onClick={() => change(resolvePreset(runtime, settings, changed.preset))}><RotateCcw /> {t('Reset to {preset}', { preset: presetName(changed.preset) })}</Button>}
    </div>
  </div>
}

const envName = /^[A-Za-z_][A-Za-z0-9_]*$/

/** The user's own environment variables for this runtime. The launcher
 * refuses reserved names and names an option already sets. */
function Environment({ env, pending, change }: {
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
  return <More open={entries.length > 0} summary={`${t('Environment variables')}${entries.length > 0 ? ` (${entries.length})` : ''}`}>
    <p className="text">{t('Passed to this runtime on every Play. Use them for runtime settings the launcher does not offer. Variables the launcher or an option above sets cannot be overridden here.')}</p>
    <div className="rows">
      {entries.map(([key, current]) => <Row key={key} title={key} description={current || t('Empty value')}>
        <Button size="icon" variant="quiet" disabled={pending} aria-label={t('Remove {name}', { name: key })}
          onClick={() => change(Object.fromEntries(entries.filter(([other]) => other !== key)))}><Trash2 /></Button>
      </Row>)}
      <Row title={t('Add a variable')} description={t("A name of letters, digits and '_', and its value. An existing name is replaced.")}>
        <div className="actions">
          <input className="text-input mono" aria-label={t('Variable name')} placeholder={t('NAME')} value={name} onChange={event => setName(event.target.value)} />
          <input className="text-input mono" aria-label={t('Variable value')} placeholder={t('value')} value={value} onChange={event => setValue(event.target.value)} />
          <Button variant="secondary" disabled={pending || !envName.test(trimmed)} onClick={add}><Plus /> {t('Add')}</Button>
        </div>
      </Row>
    </div>
  </More>
}
