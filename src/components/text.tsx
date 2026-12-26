import { marked, type MarkedToken, type Token } from 'marked'
import { Fragment, useMemo, type ReactNode } from 'react'
import { keyed, paragraphs, plain, sentences, statements } from '@/lib/text'
import { WebLink } from './shared'
import { t } from '@/lib/language'

/** A text with its keys drawn as keys. */
export function Keyed({ text, about }: { text: string; /** Nothing but keys and what they do. */ about?: boolean }) {
  return keyed(text, about).map(({ text, key }, at) => key ? <kbd key={at}>{text}</kbd> : text)
}

/** What each key does, one line each. */
export function KeyList({ text }: { text: string }) {
  return <ul className="keys">{statements(text).map((statement, at) => <li key={at}><Keyed text={statement} about /></li>)}</ul>
}

/** A plain text in paragraphs that can be read. */
export function Prose({ text }: { text: string }) {
  return <div className="prose">{paragraphs(text).map((part, at) => <p key={at}><Keyed text={part} /></p>)}</div>
}

/** Remarks that were written one after the other: each on its own. */
export function Remarks({ text }: { text: string }) {
  const all = text.split('\n').flatMap(sentences)
  return all.length < 2 ? <Prose text={text} /> : <div className="prose"><ul>{all.map((remark, at) => <li key={at}><Keyed text={remark} /></li>)}</ul></div>
}

/**
 * A text written in Markdown, for release notes. It is read into elements and
 * never into HTML: tags and pictures are left out, and only `https` links lead
 * anywhere, in the browser.
 */
export function Markdown({ text }: { text: string }) {
  const tokens = useMemo(() => marked.lexer(text, { gfm: true }), [text])
  return <div className="prose">{blocks(tokens)}</div>
}

const each = (tokens: Token[] | undefined, draw: (token: MarkedToken) => ReactNode) =>
  tokens?.map((token, at) => <Fragment key={at}>{draw(token as MarkedToken)}</Fragment>)

const blocks = (tokens: Token[] | undefined): ReactNode => each(tokens, token => {
  switch (token.type) {
    // The section above has its own heading, so all of these are below it.
    case 'heading': return token.depth < 3 ? <h3>{inline(token.tokens)}</h3> : <h4>{inline(token.tokens)}</h4>
    case 'paragraph': {
      // One that only held a picture or a tag.
      const drawn = token.tokens?.some(inner => !['image', 'html', 'br'].includes(inner.type) && inner.raw.trim())
      return drawn ? <p>{inline(token.tokens)}</p> : null
    }
    case 'text': return token.tokens ? inline(token.tokens) : plain(token.text)
    case 'list': {
      const items = token.items.map((item, at) => <li key={at}>{blocks(item.tokens)}</li>)
      return token.ordered ? <ol start={token.start || undefined}>{items}</ol> : <ul>{items}</ul>
    }
    case 'blockquote': return <blockquote>{blocks(token.tokens)}</blockquote>
    case 'code': return <pre tabIndex={0}>{token.text}</pre>
    case 'table': return <div className="table" tabIndex={0} role="group" aria-label={t('Table')}><table>
      <thead><tr>{token.header.map((cell, at) => <th key={at}>{inline(cell.tokens)}</th>)}</tr></thead>
      <tbody>{token.rows.map((row, at) => <tr key={at}>{row.map((cell, at) => <td key={at}>{inline(cell.tokens)}</td>)}</tr>)}</tbody>
    </table></div>
    // Only the words between the tags.
    case 'html': {
      const words = plain(token.text.replace(/<!--[^]*?-->|<[^>]*>/g, '')).trim()
      return words && <p>{words}</p>
    }
    default: return null
  }
})

const inline = (tokens: Token[] | undefined): ReactNode => each(tokens, token => {
  switch (token.type) {
    case 'text': return token.tokens ? inline(token.tokens) : plain(token.text)
    case 'escape': return token.text
    case 'strong': return <strong>{inline(token.tokens)}</strong>
    case 'em': return <em>{inline(token.tokens)}</em>
    case 'del': return <del>{inline(token.tokens)}</del>
    case 'codespan': return <code>{token.text}</code>
    case 'br': return <br />
    case 'link': {
      const href = token.autolink ? token.href : plain(token.href)
      return href.startsWith('https://') ? <WebLink href={href} title={href}>{inline(token.tokens)}</WebLink> : inline(token.tokens)
    }
    default: return null
  }
})
