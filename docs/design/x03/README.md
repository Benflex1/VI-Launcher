# Two directions for the look (X03)

The [product spec](../../V1-PRODUCT-SPEC.md) asks for two directions, drawn for
Play, Runtimes and Mods with the same content and states. The maintainer picks
one, and X03 builds it for all seven pages. These are drawings, not the app:
versions and numbers are examples, and the mods' pictures are cut from the
launcher's own artwork. Mod names and texts come from aVIary's public list
(MIT).

**A, Dusk** keeps today's face: the picture fills the Play page, headlines are
wide capitals, pages are in the top bar, and mods and runtimes are cards.

**B, Façade** is built like the hotels in the picture: a rail on the left, flat
colour bands, a picture with a stepped edge, and a list with details beside it
instead of cards.

## Play

| Today | A, Dusk | B, Façade |
| --- | --- | --- |
| ![Today](pictures/today-play.webp) | ![A](pictures/dusk-play.webp) | ![B](pictures/facade-play.webp) |

While shaders are prepared:

| A, Dusk | B, Façade |
| --- | --- |
| ![A](pictures/dusk-preparing.webp) | ![B](pictures/facade-preparing.webp) |

## Runtimes

One is in use and has an update, one changed since it was trusted, one is being
downloaded, one is no longer available.

| Today | A, Dusk | B, Façade |
| --- | --- | --- |
| ![Today](pictures/today-runtimes.webp) | ![A](pictures/dusk-runtimes.webp) | ![B](pictures/facade-runtimes.webp) |

## Mods

Today's page has no browser yet. A opens a page per mod; B shows it beside the
list.

| Today | A, Dusk | B, Façade |
| --- | --- | --- |
| ![Today](pictures/today-mods.webp) | ![A](pictures/dusk-mods.webp) | ![B](pictures/facade-mods.webp) |
| | ![A, one mod](pictures/dusk-mod.webp) | |

## The smallest window (740 × 580)

| | Play | Runtimes | Mods |
| --- | --- | --- | --- |
| A | ![](pictures/dusk-small-play.webp) | ![](pictures/dusk-small-runtimes.webp) | ![](pictures/dusk-small-mods.webp) |
| B | ![](pictures/facade-small-play.webp) | ![](pictures/facade-small-runtimes.webp) | ![](pictures/facade-small-mods.webp) |

## What differs

| | A, Dusk | B, Façade |
| --- | --- | --- |
| Closest to today | Yes | Same mark, picture and colours; new layout |
| Pages | Top bar; names disappear in a small window | Rail on the left; names disappear in a small window |
| Mods seen at once | 8 in the normal window, 2 in the smallest | 8 in the normal window, 5 in the smallest |
| Reading about a mod | A page of its own, and back | Beside the list in the normal window, a page of its own in the smallest |
| Pictures of mods | Large | Small in the list, large beside it |
| Type | Archivo in wide capitals for headlines, Inter for the rest, Yellowtail for "Vice City" | Archivo only, in sentence case |
| Work for X03 | Less: today's page structure stays | More: Runtimes, Mods and Saves become a list with details |

The same in both: every surface is opaque, so nothing is blurred while
scrolling; one accent colour (coral) marks the main action; status is a word and
an icon, never a colour alone; text has a contrast of at least 6:1 on every
plain surface; labels are no longer in capitals. White text on today's Play
button has a contrast of 1.8:1 at its yellow end, so both use dark text (at
least 3.7:1 on A's gradient, 8:1 on B's coral).

## Recommendation

**B.** The mod browser is the largest page still to be built, and choosing from
a few hundred mods is easier with the list and the details side by side. The
same goes for runtimes and saves. The price is more work and a less familiar
Play page. The two can also be mixed: A's Play page with B's rail and lists.

## Drawing them again

Needs `npm ci` for the fonts, Chromium and ImageMagick:

```bash
docs/design/x03/shoot.sh docs/design/x03/pictures
```

`dusk.html?page=play` (or `preparing`, `runtimes`, `mods`, `mod`) opens in a
browser as well. The folder is removed when X03 is finished.
