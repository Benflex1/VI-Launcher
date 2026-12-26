# Translating Pierhead

A language is one file, `src/languages/<code>.json`, and needs no code. Pierhead
offers every language that has a file: it starts in the one of your system, and
*Settings* lets you choose another. What is not translated yet stays English, so a
half-finished language can be used too.

A translation should come from somebody who speaks the language. If you want to
improve one that is there, change its file.

## Start a language

The name of the file is the code of the language: `de.json`, `pl.json`, or
`pt-BR.json` when it is for one country only.

With Node.js (see [CONTRIBUTING.md](../CONTRIBUTING.md#development-setup)):

```bash
echo '{}' > src/languages/de.json
npm run texts            # fills it with every text, still without a translation
```

Without it, copy `src/languages/en.json` to your file and replace the texts.

The file has two parts:

- `interface`: buttons, headings and explanations. Start here.
- `messages`: what the part behind the pages says, such as progress, checks and
  errors. Many of them are rare. It is fine to leave this part empty.

On the left is the English text, which must stay as it is. The translation goes on
the right:

```json
"Install {name}": "{name} installieren",
```

## Rules

- **`{name}` stands for something** that Pierhead fills in: a name, a number, a
  folder. Keep every one, spelled the same, and put it where your language needs it.
  In `messages`, some have only a number, such as `{1}`.
- **Numbers** have a form for each case your language has. The names are those of
  [Unicode](https://www.unicode.org/cldr/charts/latest/supplemental/language_plural_rules.html):
  `zero`, `one`, `two`, `few`, `many` and `other`. Only `other` is needed; the form
  for one may leave the number out.

  ```json
  "{count} mods": { "one": "{count} mod", "few": "{count} mody", "many": "{count} modów", "other": "{count} moda" }
  ```

- **Names stay**: Pierhead, Proton, Steam, the runtimes and mods, and what is written
  in files, such as `host.json`.
- Name a page or a button in a sentence as it is named on the page.
- Write as the English texts do: short and plain, as one person to another. A button
  says what it does.

## Look at it

```bash
npm run demo
```

It prints an address, usually `http://127.0.0.1:5173/`. Add `?language=de` to it for
Play, and `?language=de&case=mods` for another page. The names of all cases are in `qa/demo/cases.ts`. A few of them press buttons first, which they find
by their English names; those show the page before that.

Before you open a pull request:

```bash
npm run texts:check
```

It names every translation with a missing or misspelled `{name}`, and says how much is
translated. CI runs it too.

## What is not translated

- Desktop notifications, the menu of the tray symbol and the desktop entry.
- What others wrote: descriptions of mods, release notes, logs.
- Languages that are written from right to left can be translated, but the pages are
  not mirrored yet.

## For developers

- Write English inside `t('…')`, `plural(count, '…', '…')` or `rich('…')` from
  `src/lib/language.ts`, with the whole sentence in one text. A sentence made of
  parts cannot be translated.
- The back end writes English as before. What it says goes through `said()`, which
  finds the message again, also with something filled in.
- `npm run texts` after a text changed collects all of them in `en.json` and brings
  the other files up to date. A text that changed has to be translated again.
- `npm run test:layout -- --made-up` shows every page in a language that nobody
  speaks, whose words are longer than in English. It finds texts that cannot be
  translated and places where a longer word does not fit.
