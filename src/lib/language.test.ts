import { createElement } from 'react'
import { renderToStaticMarkup } from 'react-dom/server'
import { afterEach, describe, expect, it } from 'vitest'
import { fitting, listing, locale, nameOf, plural, rich, said, speak, t } from './language'

const german = {
  interface: {
    'Play': 'Spielen',
    'Install {name}': '{name} installieren',
    'Not translated yet': '',
    '{count} mods': { one: 'eine Mod', other: '{count} Mods' },
    'From {link}, by {author}': 'Von {author}, {link}',
    'the version before': 'die Version davor',
  },
  messages: {
    'The game is running.': 'Das Spiel läuft.',
    'Could not open {1}: {error}': '{1} ging nicht auf: {error}',
    'Could not open {1}: {error}. Close the other window.': '{1} ging nicht auf: {error}. Schließe das andere Fenster.',
    'permission denied': 'keine Berechtigung',
    '{1} of {2}': '{1} von {2}',
  },
}
afterEach(() => speak('en', null))

describe('in English', () => {
  it('fills in what a text is about', () => {
    expect(t('Install {name}', { name: 'LarpCity' })).toBe('Install LarpCity')
    expect(t('Nothing to fill {in}', {})).toBe('Nothing to fill {in}')
    expect(plural(1, 'one mod', '{count} mods')).toBe('one mod')
    expect(plural(0, 'one mod', '{count} mods')).toBe('0 mods')
    expect(listing(['a', 'b', 'c'])).toBe('a, b and c')
  })

  it('leaves what the back end says and the dates of the system alone', () => {
    expect(said('The game is running.')).toBe('The game is running.')
    expect(locale()).toBeUndefined()
  })
})

describe('in another language', () => {
  it('uses its texts, also in another order', () => {
    speak('de', german)
    expect(t('Play')).toBe('Spielen')
    expect(t('Install {name}', { name: 'LarpCity' })).toBe('LarpCity installieren')
    expect(renderToStaticMarkup(rich('From {link}, by {author}', { author: 'Marlow', link: createElement('b', null, 'example') }))).toBe('Von Marlow, <b>example</b>')
    expect(listing(['a', 'b', 'c'])).toBe('a, b und c')
    expect(locale()).toBe('de')
  })

  it('stays English where something is missing', () => {
    speak('de', german)
    expect(t('Not translated yet')).toBe('Not translated yet')
    expect(t('Never heard of')).toBe('Never heard of')
    expect(plural(2, 'one file', '{count} files')).toBe('2 files')
  })

  it('has as many forms of a number as the language', () => {
    speak('de', german)
    expect([1, 2].map(count => plural(count, 'one mod', '{count} mods'))).toEqual(['eine Mod', '2 Mods'])
    speak('pl', { interface: { '{count} mods': { one: '{count} mod', few: '{count} mody', many: '{count} modów', other: '{count} moda' } } })
    expect([1, 3, 5, 22].map(count => plural(count, 'one mod', '{count} mods'))).toEqual(['1 mod', '3 mody', '5 modów', '22 mody'])
  })

  it('understands what the back end says', () => {
    speak('de', german)
    expect(said('The game is running.')).toBe('Das Spiel läuft.')
    // What a message holds can be one that is known too.
    expect(said('Could not open /home/lucia/a.zip: permission denied')).toBe('/home/lucia/a.zip ging nicht auf: keine Berechtigung')
    // The message with the most words of its own is meant.
    expect(said('Could not open a.zip: permission denied. Close the other window.')).toBe('a.zip ging nicht auf: keine Berechtigung. Schließe das andere Fenster.')
    expect(said('The game is running. Could not open b.zip: busy')).toBe('Das Spiel läuft. b.zip ging nicht auf: busy')
  })

  it('does not touch what nobody translated', () => {
    speak('de', german)
    // Too few words of its own to tell what was meant.
    expect(said('3 of 4')).toBe('3 of 4')
    expect(said('Hawk 2.0 by $& and $1')).toBe('Hawk 2.0 by $& and $1')
    expect(said('Could not open $1.zip: $& $`')).toBe('$1.zip ging nicht auf: $& $`')
    expect(said('')).toBe('')
  })
})

describe('which language', () => {
  it('takes the first the user reads', () => {
    const there = ['de', 'en', 'pt-BR']
    expect(fitting(['fr-FR', 'de-AT', 'en-US'], there)).toBe('de')
    expect(fitting(['en-US', 'de'], there)).toBe('en')
    expect(fitting(['pt'], there)).toBe('pt-BR')
    expect(fitting(['pt-br'], there)).toBe('pt-BR')
    expect(fitting(['ja', 'ko'], there)).toBe('en')
    expect(fitting([], there)).toBe('en')
  })

  it('has the name that its speakers use', () => {
    expect(nameOf('de')).toBe('Deutsch')
    expect(nameOf('fr')).toBe('Français')
  })
})
