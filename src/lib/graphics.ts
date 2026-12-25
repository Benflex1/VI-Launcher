import type { Mode, Option, Preset, Runtime, Settings } from './api'

/** One setting, as the Graphics page and Play's quick settings both show it. */
export interface Control {
  id: string
  label: string
  description: string
  value: string
  /** What can be chosen now, and the settings each choice leads to. */
  choices: { value: string; label: string; settings: Settings }[]
  /** Why it has no effect at the moment. */
  unavailable?: string
}

type Field = 'output' | 'upscaler' | 'quality' | 'frameGeneration'
type Named = Exclude<Preset, 'Custom'>

const named = ['Recommended', 'Quality', 'Balanced', 'Performance'] as const

/** The parts of a graphics mode. `option` is the option of a runtime that
 * lets the user set the same thing itself. */
const fields: Record<Field, { label: string; description: string; option: string }> = {
  output: { label: 'Output resolution', description: 'The size of the picture on your monitor.', option: 'resolution' },
  upscaler: { label: 'Upscaler', description: 'Makes the full picture from a smaller one that the game renders.', option: 'upscaler' },
  quality: { label: 'Quality mode', description: 'How small the game renders. Smaller is faster and less sharp.', option: 'upscaler-mode' },
  frameGeneration: { label: 'Frame generation', description: 'Generated pictures between the real ones: smoother motion, a little more input delay.', option: 'frame-generation' },
}
const fieldNames = Object.keys(fields) as Field[]

export const size = (text: string) => text.replace('x', ' × ')

export const currentMode = (runtime: Runtime, settings: Settings): Mode =>
  runtime.modes.find(mode => mode.id === settings.mode) ?? runtime.modes[0]

const optionValue = (settings: Settings, option: Option) => settings.options[option.id] ?? option.default

/** The presets a runtime has. Custom is no choice, only what a change leads to. */
export function availablePresets(runtime: Runtime, current?: Preset): Preset[] {
  return [...named.filter(preset => runtime.presets[preset] !== undefined), ...(current === 'Custom' ? ['Custom' as const] : [])]
}

export function resolvePreset(runtime: Runtime, current: Settings, preset: Preset): Settings {
  if (preset === 'Custom') return { ...current, preset }
  const mode = runtime.presets[preset]
  if (!mode) return current
  return {
    preset,
    mode,
    options: Object.fromEntries(runtime.options.map(option => [option.id, option.default])),
    // Environment variables are the user's own and not part of a preset.
    ...(current.env && { env: current.env }),
  }
}

/** The names of the settings in which `settings` differs from a preset. */
function differences(runtime: Runtime, settings: Settings, preset: Named): string[] {
  const now = currentMode(runtime, settings)
  const then = runtime.modes.find(mode => mode.id === runtime.presets[preset])
  return [
    ...fieldNames.filter(field => then && then[field] !== now[field]).map(field => fields[field].label),
    ...runtime.options.filter(option => optionValue(settings, option) !== option.default).map(option => option.label),
  ]
}

/** The preset that `settings` come closest to and what is different in them. */
function nearest(runtime: Runtime, settings: Settings) {
  return named.filter(preset => runtime.presets[preset] !== undefined)
    .map(preset => ({ preset, changes: differences(runtime, settings, preset) }))
    .reduce<{ preset: Named; changes: string[] } | null>((best, next) =>
      best && best.changes.length <= next.changes.length ? best : next, null)
}

/** What a change leads to: the preset that is exactly like it, or Custom. */
function changed(runtime: Runtime, settings: Settings): Settings {
  const same = nearest(runtime, settings)
  return resolvePreset(runtime, settings, same?.changes.length === 0 ? same.preset : 'Custom')
}

/** What was changed, and from which preset. Nothing for a preset as it is. */
export function changedFrom(runtime: Runtime, settings: Settings) {
  const from = settings.preset === 'Custom' ? nearest(runtime, settings) : null
  return from?.changes.length ? from : null
}

/** An option's values with its default first: for an installed runtime that
 * is the choice that leaves the setting to the game. */
export function optionControl(runtime: Runtime, settings: Settings, option: Option): Control {
  return {
    id: option.id,
    label: option.label,
    description: option.description,
    value: optionValue(settings, option),
    choices: Object.entries(option.values)
      .sort(([a], [b]) => Number(b === option.default) - Number(a === option.default))
      .map(([value, label]) => ({
        value, label, settings: changed(runtime, { ...settings, options: { ...settings.options, [option.id]: value } }),
      })),
    ...(option.requiresFrameGeneration && currentMode(runtime, settings).frameGeneration === 'Off'
      && { unavailable: 'Unavailable · frame generation off' }),
  }
}

/** A part of the graphics mode, with the values that go with its other parts.
 * Nothing if the runtime leaves it open or has an option of its own for it. */
export function modeControl(runtime: Runtime, settings: Settings, field: Field): Control | null {
  const { label, description, option } = fields[field]
  const mode = currentMode(runtime, settings)
  if (mode[field] === 'Runtime default' || runtime.options.some(own => own.id === option)) return null
  const compatible = runtime.modes.filter(candidate =>
    fieldNames.every(other => other === field || candidate[other] === mode[other]))
  return {
    id: field,
    label,
    description,
    value: mode[field],
    choices: [...new Map(compatible.map(candidate => [candidate[field], candidate])).values()].map(candidate => ({
      value: candidate[field],
      label: field === 'output' ? size(candidate.output) : candidate[field],
      settings: changed(runtime, { ...settings, mode: candidate.id }),
    })),
  }
}

/** The settings that are changed most: upscaler, frame generation, network. */
export function quickControls(runtime: Runtime, settings: Settings): Control[] {
  const own = (id: string) => {
    const option = runtime.options.find(option => option.id === id)
    return option && optionControl(runtime, settings, option)
  }
  const ofMode = (field: Field) => new Set(runtime.modes.map(mode => mode[field])).size > 1
    ? modeControl(runtime, settings, field) : null
  return [
    // With one upscaler built in, its quality is what can be chosen.
    own('upscaler') ?? ofMode('upscaler') ?? ofMode('quality'),
    own('frame-generation') ?? ofMode('frameGeneration'),
    own('network'),
  ].filter(control => control != null)
}

/** The mode names no upscaler or frame generation: the runtime, or the game,
 * keeps those settings itself. */
const keptElsewhere = (mode: Mode) => mode.upscaler !== 'Off'
  && mode.quality === mode.upscaler && mode.frameGeneration === mode.upscaler

/** The graphics settings in a few words, for the top of Play. */
export function summary(runtime: Runtime, settings: Settings): string[] {
  const mode = currentMode(runtime, settings)
  const label = (id: string) => {
    const option = runtime.options.find(option => option.id === id)
    return option?.values[optionValue(settings, option)]
  }
  /** What the user chose in place of the runtime's default. */
  const chosen = (id: string) => {
    const option = runtime.options.find(option => option.id === id)
    return option && optionValue(settings, option) !== option.default ? label(id) : undefined
  }
  const withFrames = (generated: string) => generated === 'Off' ? 'Frame generation off' : `${generated} frame generation`
  const generated = chosen('frame-generation')
  const own = [chosen('upscaler'), generated && withFrames(generated)].filter(Boolean)
  return [...new Set([
    chosen('resolution') ?? (keptElsewhere(mode) && own.length ? undefined : size(mode.output)),
    label('display'),
    label('console'),
    ...(keptElsewhere(mode) ? own.length ? own : [mode.upscaler] : [
      mode.quality === 'Fixed' ? mode.upscaler : `${mode.upscaler} ${mode.quality}`,
      mode.frameGeneration === 'Off' ? 'Frame generation off' : `${mode.frameGeneration} ${label('fg-generator') ?? 'frame generation'}`,
    ]),
  ].filter((part): part is string => Boolean(part)))]
}

const audience: Record<Named, string> = {
  Recommended: 'For most graphics cards.',
  Quality: 'For strong graphics cards.',
  Balanced: 'For mid-range graphics cards.',
  Performance: 'For weaker graphics cards.',
}

const pixels = (text: string) => {
  const [, width, height] = text.match(/(\d+)\s*[x×]\s*(\d+)/) ?? []
  return width ? Number(width) * Number(height) : 0
}

/** Who a preset is for and what it gives up, compared with the others. */
export function presetNote(runtime: Runtime, preset: Preset): string {
  if (preset === 'Custom') return 'Your own mix of settings.'
  const modes = named.map(name => runtime.modes.find(mode => mode.id === runtime.presets[name])).filter(mode => mode !== undefined)
  const mode = runtime.modes.find(mode => mode.id === runtime.presets[preset])
  if (!mode || keptElsewhere(mode)) return `Leaves everything as ${runtime.name} has it.`
  const best = (field: 'output' | 'internal') => modes.reduce((best, next) => pixels(next[field]) > pixels(best[field]) ? next : best)
  const largest = best('output')
  const costs = [
    pixels(mode.output) < pixels(largest.output) && `the ${size(largest.output)} picture`,
    pixels(mode.internal) < pixels(best('internal').internal) && 'some sharpness',
    mode.frameGeneration !== 'Off' ? 'a little responsiveness, for smoother motion'
      : modes.some(other => other.frameGeneration !== 'Off') && 'the smoother motion of generated frames',
  ].filter(cost => cost !== false)
  if (!costs.length) return audience[preset]
  return `${audience[preset]} Gives up ${list(costs)}.`
}

/** "a", "a and b", "a, b and c". */
export const list = (items: string[]) => items.length < 2 ? items.join('')
  : `${items.slice(0, -1).join(', ')} and ${items[items.length - 1]}`
