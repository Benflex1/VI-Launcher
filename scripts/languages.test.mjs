import { describe, expect, it } from 'vitest'
import { messagesOf, mistake } from './languages.mjs'

describe('what is collected from Rust', () => {
  const texts = source => messagesOf(source)

  it('are the messages, with a number for every nameless value', () => {
    expect(texts('Err(format!("Could not open {}: {error}", path.display()))')).toEqual(['Could not open {1}: {error}'])
    expect(texts('"Close the \\"game\\" first, \\\n         then try again."')).toEqual(['Close the "game" first, then try again.'])
    expect(texts('let size = format!("At most {:.1} of {total:>4} MiB are free", x);')).toEqual(['At most {1} of {total} MiB are free'])
  })

  it('are not comments, tests, keys or what only developers read', () => {
    expect(texts('// "This is a comment."\n/* "And another comment." */ let key = "runtime-id"; let quote = \'"\';')).toEqual([])
    expect(texts('.expect("The lock is never poisoned")')).toEqual([])
    expect(texts('println!("Usage of the program")')).toEqual([])
    expect(texts('#[cfg(test)]\nmod tests {\n    fn a() { "Only in the tests" }\n}\nfn b() { "After the tests" }\n')).toEqual(['After the tests'])
  })
})

describe('a translation', () => {
  it('has the same values as its text', () => {
    expect(mistake('Install {name}', 'Install {name}', '{name} installieren')).toBeNull()
    expect(mistake('Install {name}', 'Install {name}', 'Installieren')).toMatch('must have {name}')
    expect(mistake('Install {name}', 'Install {name}', '{Name} installieren')).toMatch('must have {name}')
    expect(mistake('Play', 'Play', 'Spiele {name}')).toMatch('must have no values')
    expect(mistake('Play', 'Play', '')).toBeNull()
  })

  it('has the forms of a number', () => {
    const english = { one: '{count} mod', other: '{count} mods' }
    expect(mistake('{count} mods', english, { one: 'eine Mod', other: '{count} Mods' })).toBeNull()
    expect(mistake('{count} mods', english, { other: '' })).toBeNull()
    expect(mistake('{count} mods', english, { other: '{anzahl} Mods' })).toMatch('must have {count}')
    expect(mistake('{count} mods', english, { two: 'x', several: 'y' })).toMatch('unknown form "several"')
    expect(mistake('{count} mods', english, 'Mods')).toMatch('forms by number')
  })
})
