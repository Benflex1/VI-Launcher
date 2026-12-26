# The runtime list

Which runtimes the launcher offers to install is data:
[`catalog/runtimes.json`](../catalog/runtimes.json). A merged change to that
file reaches every launcher from 0.10 on the next time its runtime list is
opened. No release is needed to add a project, follow one that moved, or stop
offering one that ended.

## What an entry can and cannot do

An entry chooses among things the launcher already implements. It cannot bring
an address, a script, a command or a digest of its own, and nothing in it turns
a check or the safety warning off.

| Key | Meaning |
| --- | --- |
| `id` | Letters, digits, `-` and `_`. Never changes: it names the install folder and the save profile. |
| `name` | Shown to the user. Letters, digits, spaces and `._+-`, at most 40. |
| `source` | Where releases come from and how they are checked. `github`: the SHA-256 GitHub records. `gitea`: the project's own `SHA256SUMS.txt`, on the forge named by `host`. `radicle`: the source, signed by the maintainer the project's ID names. |
| `host` | With `gitea` only: `git.larpcity.xyz` or `git.victorybogdy.com`, the forges the launcher knows. |
| `repo` | `owner/name` on that source, or the project's ID on Radicle (without `rad:`). |
| `kind` | What is in the package, which decides how it is started and built: `larp-linux`, `vodka`, `victory-bogdy`, or `pengvin`, which goes with `radicle`. |
| `package` | The file of a release: `{"name": …}`, or `{"prefix": …, "suffix": …}` around the version. `"split": true` when it is published in numbered parts. Left out for `radicle`, which has source only. |
| `tag` | Only for a project that replaces one rolling release in place. |
| `buildable` | Offers **Build from source**, for the kinds that have a recipe. |
| `summary`, `note` | One or two sentences about the project. |
| `needs` | `gpu`: any one of `amd`, `amd-rdna2` (Radeon RX 6000 or newer), `nvidia`, `intel`. `cpu`: all of `avx`, `avx2`, `avx512f`, `bmi2`, `fma`. The card says what a computer lacks. |
| `retired` | Why the project can no longer be installed. |

A new source, host or kind, or a new check, is code and needs a launcher release.
Launchers that do not know an entry's `source`, `host` or `kind` leave that entry out,
so it can be listed as soon as the first launcher supports it.

### Radicle

A Radicle ID is the hash of the project's first identity document, and that
document names the maintainer's key. The ID in the list therefore decides whose
signature counts, and no key is written down anywhere else. The launcher reads
the source over HTTPS from public Radicle servers and refuses it unless

- the identity document has the hash in the ID;
- the maintainer's list of refs carries their Ed25519 signature and names this
  project;
- the commit received is the one in that list; and
- an update follows the installed version, so a server cannot hand out an older
  one. A version you choose has to be in the signed history.

The titles and notes that a server sends with the versions are not signed. They
are only shown.

A first install cannot tell whether a server holds back a newer release. A
project that needs several signatures, or whose later identity document drops
the first key, is refused.

## Changing the list

1. Edit the file and raise `revision` by one. Launchers keep the list with the
   highest revision; CI refuses a change without a higher one.
2. Run `cargo test --manifest-path src-tauri/Cargo.toml runtime_list`. It
   refuses unknown keys, unsafe names and duplicate IDs.
3. For a new or moved project, look at the project first: users are told that
   nobody reviews it, but the list still sends them there. Install it once with
   a launcher built from the branch.
4. Merge. GitHub serves the file from `master` after a few minutes.

**A project ended:** set `retired` to the reason. New users no longer see it;
an installed copy keeps working and says why there are no updates.
**A project moved:** change `source`, `host` and `repo`, and only after the old
page says so itself: whoever asks for the change may not speak for the project.
A forge the launcher does not know needs a release first. Everyone who installed it is
asked to trust the new project before the next update; until then their copy
stays as it is.
**Removing an entry** has the same effect as retiring it, without a reason.
Prefer `retired`.

**Before the list says so:** when an install or update is refused, the launcher
asks the project's host about the project itself. If the host answers that it is
blocked or gone, the card says **No longer available**, with the reason and
**Try again**. That ends when the host answers again or the list names a new
home. A missing release, a rate limit or a host that is down do not count, and
nothing is asked before the user presses a button. The launcher never looks for
a mirror.

## Which runtime is recommended

One runtime at most is marked **Recommended for this computer** and comes first,
with the reason. It is the native one when everything in its `needs` is known to
be there, otherwise the first entry of the list whose `needs` are met. So the
order in the file matters. A card that cannot be identified is not reported as
missing, but it does not count as supported either. The generation of an AMD
card is what the `amdgpu` driver reports (Linux 5.18 or newer).

In a computer with several graphics chips a card counts before the one in the
processor, then the one with the most memory. `"gpu"` in `host.json` can name
another one.

## In the launcher

- The list is read when a page that shows it is opened, at most once an hour,
  from one address compiled into the build
  (`https://raw.githubusercontent.com/Benflex1/VI-Launcher/master/catalog/runtimes.json`).
  The request is a plain download and says nothing about the user or their
  computer.
- The page shows the list it knows at once: the newer of the fetched copy
  (`runtime-list.json` in the data folder) and the one embedded in the build.
- A list that is not valid, needs a newer launcher or is older than the known
  one is ignored as a whole, and so is an answer that is not the list.
- An installed copy keeps the entry it came from in its `vi-install.json`. A
  changed list never changes an installed runtime by itself.

The list is not signed. Whoever can merge into `master` can change it, and
GitHub and HTTPS vouch for the transport. A changed list can therefore point an
entry at another project on a known host, which users are asked to trust before
anything is installed. It is signed together with the launcher's own updates
from 0.12 (roadmap D01).
