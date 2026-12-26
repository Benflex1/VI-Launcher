import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'
import { api } from '@/lib/api'
import { keyed, paragraphs, plain, sentences, statements } from '@/lib/text'
import { KeyList, Markdown, Prose, Remarks } from './text'

const keys = (text: string, about = false) => keyed(text, about).map(({ text, key }) => key ? `[${text}]` : text).join('')

describe('A text from a list', () => {
  it('ends its sentences where they end', () => {
    expect(sentences('Requires PengVIn 0.3.1 or newer (e.g. 0.4. Not 0.2). For build 1.0.2.1 only! Is it fast? "Yes." See v. notes e.g. Those. 3 more.')).toEqual([
      'Requires PengVIn 0.3.1 or newer (e.g. 0.4. Not 0.2).', 'For build 1.0.2.1 only!', 'Is it fast?', '"Yes."', 'See v. notes e.g. Those.', '3 more.',
    ])
    expect(sentences('An open (bracket. That stays open.')).toEqual(['An open (bracket. That stays open.'])
    expect(sentences('')).toEqual([])
  })

  it('becomes paragraphs only when it is long, and never loses a word', () => {
    expect(paragraphs('One.\n\nTwo. Three.\nFour.')).toEqual(['One.', 'Two. Three.', 'Four.'])
    const long = Array.from({ length: 12 }, (_, at) => `Sentence number ${at} says something about this mod.`).join(' ')
    const parts = paragraphs(long)
    expect(parts.length).toBeGreaterThan(1)
    expect(parts.join(' ')).toBe(long)
    expect(Math.max(...parts.map(part => part.length))).toBeLessThan(341)
    const word = 'x'.repeat(900)
    expect(paragraphs(word)).toEqual([word])
  })

  it('tells what each key does', () => {
    expect(statements('F3 opens it (rebindable; see Mods); arrows move · Esc: back.')).toEqual(['F3 opens it (rebindable; see Mods)', 'arrows move', 'Esc: back'])
    expect(keys('F7 or RB + D-Pad Left; Ctrl+Shift+L; Page Up / PageDown; Numpad 3; A / Cross; Enter', true)).toBe('[F7] or [RB] + [D-Pad Left]; [Ctrl]+[Shift]+[L]; [Page Up] / [PageDown]; [Numpad 3]; [A] / [Cross]; [Enter]')
    expect(keys('Hold Left Mouse or RT', true)).toBe('Hold Left Mouse or [RT]')
  })

  it('does not take words for keys', () => {
    expect(keys('Enter the car. A menu opens, and I can use C/C++ or F1 cars; press Enter, hold X or tap Space.')).toBe('Enter the car. A menu opens, and I can use C/C++ or [F1] cars; press [Enter], hold [X] or tap [Space].')
    expect(keys('Q, G and LB act while you hold a drink. A bar.')).toBe('[Q], [G] and [LB] act while you hold a drink. A bar.')
    expect(keys('Plan B and vitamin C')).toBe('Plan B and vitamin C')
    expect(keys('Alternatives, LBJ, F16, RB26, D-Padded')).toBe('Alternatives, LBJ, F16, RB26, D-Padded')
  })

  it('is laid out', () => {
    const { container } = render(<><Prose text={'One.\n\nPress F7.'} /><Remarks text="Only one." /><Remarks text="First. Second." /><KeyList text="F7 opens; F8 closes" /></>)
    expect([...container.querySelectorAll('p')].map(p => p.textContent)).toEqual(['One.', 'Press F7.', 'Only one.'])
    expect(screen.getAllByRole('listitem').map(item => item.textContent)).toEqual(['First.', 'Second.', 'F7 opens', 'F8 closes'])
    expect([...container.querySelectorAll('kbd')].map(key => key.textContent)).toEqual(['F7', 'F7', 'F8'])
  })
})

describe('Release notes', () => {
  it('are laid out as they were written', () => {
    const { container } = render(<Markdown text={'## Changed &amp; new\n\n- **Faster** `a &lt; b`\n  - by half\n\n3. third\n\n> said\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\nsha256  file\n```\nEnd &copy;'} />)
    expect(screen.getByRole('heading', { level: 3 })).toHaveTextContent('Changed & new')
    expect(container.querySelector('li > ul > li')).toHaveTextContent('by half')
    expect(container.querySelector('strong')).toHaveTextContent('Faster')
    expect(container.querySelector('code')?.textContent).toBe('a &lt; b')
    expect(container.querySelector('ol')).toHaveAttribute('start', '3')
    expect(container.querySelector('blockquote')).toHaveTextContent('said')
    expect(screen.getAllByRole('cell').map(cell => cell.textContent)).toEqual(['1', '2'])
    expect(container.querySelector('pre')?.textContent).toBe('sha256  file')
    expect(container).toHaveTextContent('End ©')
    render(<Markdown text={'<p align="center">\nCentred &amp; kept\n</p>\n<!-- not this -->'} />)
    expect(screen.getByText('Centred & kept')).toBeInTheDocument()
    expect(screen.queryByText(/not this/)).toBeNull()
  })

  it('load nothing, run nothing and lead only to https', async () => {
    const open = vi.spyOn(api, 'openWebLink').mockResolvedValue()
    const { container } = render(<Markdown text={'<img src=x onerror=alert(1)><script>alert(1)</script>\n\n![shot](https://example.com/a.png)\n\n<b>Bold</b> [bad](javascript:alert(1)) [file](file:///etc/passwd) [plain](http://example.com) [guide](https://example.com/?a=1&amp;b=2) https://example.org/x'} />)
    expect(container.querySelector('img, script, b, iframe')).toBeNull()
    const links = screen.getAllByRole('link')
    expect(links.map(link => [link.textContent, link.getAttribute('href')])).toEqual([['guide', 'https://example.com/?a=1&b=2'], ['https://example.org/x', 'https://example.org/x']])
    expect(container).toHaveTextContent('Bold bad file plain guide')
    await userEvent.click(links[0])
    expect(open).toHaveBeenCalledExactlyOnceWith('https://example.com/?a=1&b=2')
  })

  it('know a character by its name or number', () => {
    expect(plain('&lt;b&gt; &#39;x&#x27; &nope; &#0; &#99999999; &')).toBe("<b> 'x' &nope; &#0; &#99999999; &")
  })
})
