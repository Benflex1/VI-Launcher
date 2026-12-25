import { describe, expect, it } from 'vitest'
import type { Option, Runtime, Settings } from './api'
import { availablePresets, changedFrom, modeControl, optionControl, presetNote, quickControls, resolvePreset, summary } from './graphics'
import { runtime as fixture } from '@/test/fixtures'

const option = (id: string, label: string, values: Record<string, string>, fallback: string): Option =>
  ({ id, label, description: `${label}.`, default: fallback, values, advanced: false, requiresFrameGeneration: false })

const mode = (id: string, output: string, internal: string, quality: string, frameGeneration: string) =>
  ({ id, output, internal, upscaler: 'AMD FSR', quality, frameGeneration })

/** The modes and presets of the CNF builds. */
const cnf: Runtime = {
  ...fixture,
  modes: [
    mode('fg', '2560x1440', '≈ 1707 × 960', 'Quality', '2×'),
    mode('native', '2560x1440', '≈ 1707 × 960', 'Quality', 'Off'),
    mode('balanced', '2560x1440', '≈ 1506 × 847', 'Balanced', '2×'),
    mode('small', '1920x1080', '≈ 1280 × 720', 'Quality', '2×'),
    mode('small-native', '1920x1080', '≈ 1280 × 720', 'Quality', 'Off'),
  ],
  presets: { Recommended: 'fg', Quality: 'native', Balanced: 'balanced', Performance: 'small' },
  options: [
    option('console', 'Console profile', { 'series-x': 'Series X', 'series-s': 'Series S' }, 'series-x'),
    { ...option('fg-generator', 'Frame generator', { fsr: 'AMD FSR', mvfg: 'MVFG' }, 'fsr'), requiresFrameGeneration: true },
  ],
}

/** A runtime that keeps its own settings, such as PengVIn. */
const own: Runtime = {
  ...fixture,
  name: 'PengVIn',
  modes: [{ id: 'default', output: 'Set in PengVIn', internal: 'Set by PengVIn', upscaler: 'Set in PengVIn', quality: 'Set in PengVIn', frameGeneration: 'Set in PengVIn' }],
  presets: { Recommended: 'default' },
  options: [
    option('upscaler', 'Upscaler', { dlss: 'NVIDIA DLSS', pengvin: 'Set in PengVIn' }, 'pengvin'),
    option('frame-generation', 'Frame generation', { off: 'Off', lite: 'DLSS Lite', pengvin: 'Set in PengVIn' }, 'pengvin'),
    option('resolution', 'Output resolution', { '1920x1080': '1920 × 1080', pengvin: 'Set in PengVIn' }, 'pengvin'),
    option('network', 'Network access', { blocked: 'Blocked', allowed: 'Allowed' }, 'blocked'),
  ],
}

const start = (runtime: Runtime) => resolvePreset(runtime, { preset: 'Custom', mode: '', options: {} }, 'Recommended')
const choose = (runtime: Runtime, settings: Settings, id: string, value: string) => {
  const control = [
    ...runtime.options.map(option => optionControl(runtime, settings, option)),
    ...(['output', 'upscaler', 'quality', 'frameGeneration'] as const).map(field => modeControl(runtime, settings, field)),
  ].find(control => control?.id === id)
  return control!.choices.find(choice => choice.value === value)!.settings
}

describe('Presets', () => {
  it('say who they are for and what they give up, compared with each other', () => {
    expect(presetNote(cnf, 'Recommended')).toBe('For most graphics cards. Gives up a little responsiveness, for smoother motion.')
    expect(presetNote(cnf, 'Quality')).toBe('For strong graphics cards. Gives up the smoother motion of generated frames.')
    expect(presetNote(cnf, 'Balanced')).toBe('For mid-range graphics cards. Gives up some sharpness and a little responsiveness, for smoother motion.')
    expect(presetNote(cnf, 'Performance')).toBe('For weaker graphics cards. Gives up the 2560 × 1440 picture, some sharpness and a little responsiveness, for smoother motion.')
    expect(presetNote(own, 'Recommended')).toBe('Leaves everything as PengVIn has it.')
  })

  it('list Custom only while it applies', () => {
    expect(availablePresets(own, 'Recommended')).toEqual(['Recommended'])
    expect(availablePresets(own, 'Custom')).toEqual(['Recommended', 'Custom'])
  })
})

describe('A change', () => {
  it('leads to Custom and names the preset and the settings that differ', () => {
    let settings = choose(cnf, start(cnf), 'console', 'series-s')
    expect(settings.preset).toBe('Custom')
    expect(changedFrom(cnf, settings)).toEqual({ preset: 'Recommended', changes: ['Console profile'] })
    settings = choose(cnf, settings, 'output', '1920x1080')
    expect(changedFrom(cnf, settings)).toEqual({ preset: 'Performance', changes: ['Console profile'] })
    settings = choose(cnf, settings, 'frameGeneration', 'Off')
    expect(changedFrom(cnf, settings)?.changes).toHaveLength(2)
  })

  it('that ends at a preset is that preset, complete', () => {
    const settings = choose(cnf, { ...start(cnf), env: { DXVK_HUD: 'fps' } }, 'frameGeneration', 'Off')
    expect(settings).toEqual({ preset: 'Quality', mode: 'native', options: { console: 'series-x', 'fg-generator': 'fsr' }, env: { DXVK_HUD: 'fps' } })
    expect(changedFrom(cnf, settings)).toBeNull()
    const back = choose(own, choose(own, start(own), 'network', 'allowed'), 'network', 'blocked')
    expect(back).toEqual(start(own))
  })

  it('is none for settings an earlier version saved as Custom without one', () => {
    expect(changedFrom(cnf, { preset: 'Custom', mode: 'fg', options: {} })).toBeNull()
  })

  it('works without a Recommended preset', () => {
    const victory = { ...cnf, presets: { Balanced: 'balanced' } }
    expect(changedFrom(victory, { preset: 'Custom', mode: 'fg', options: {} })).toEqual({ preset: 'Balanced', changes: ['Quality mode'] })
  })
})

describe('Quick controls', () => {
  const ids = (runtime: Runtime, settings = start(runtime)) => quickControls(runtime, settings).map(control => control.id)

  it('are the runtime\'s own options, or the parts of its modes that can differ', () => {
    expect(ids(own)).toEqual(['upscaler', 'frame-generation', 'network'])
    expect(ids(cnf)).toEqual(['quality', 'frameGeneration'])
  })

  it('leave out what a runtime does not let anyone choose', () => {
    expect(ids({ ...own, options: [] })).toEqual([])
  })

  it('offer only what goes with the other settings', () => {
    const [quality] = quickControls(cnf, choose(cnf, start(cnf), 'frameGeneration', 'Off'))
    expect(quality.choices.map(choice => choice.value)).toEqual(['Quality'])
  })

  it('put the default first and say when an option has no effect', () => {
    const [upscaler] = quickControls(own, start(own))
    expect(upscaler.choices.map(choice => choice.value)).toEqual(['pengvin', 'dlss'])
    const generator = cnf.options[1]
    expect(optionControl(cnf, start(cnf), generator).unavailable).toBeUndefined()
    expect(optionControl(cnf, choose(cnf, start(cnf), 'frameGeneration', 'Off'), generator).unavailable).toMatch(/frame generation off/)
  })
})

describe('The summary on Play', () => {
  it('names what was chosen in place of the runtime\'s own settings', () => {
    expect(summary(own, start(own))).toEqual(['Set in PengVIn'])
    let settings = choose(own, start(own), 'upscaler', 'dlss')
    expect(summary(own, settings)).toEqual(['NVIDIA DLSS'])
    settings = choose(own, settings, 'frame-generation', 'lite')
    expect(summary(own, choose(own, settings, 'resolution', '1920x1080'))).toEqual(['1920 × 1080', 'NVIDIA DLSS', 'DLSS Lite frame generation'])
    expect(summary(cnf, start(cnf))).toEqual(['2560 × 1440', 'Series X', 'AMD FSR Quality', '2× AMD FSR'])
  })
})
