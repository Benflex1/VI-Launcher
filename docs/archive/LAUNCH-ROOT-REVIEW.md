# Launch-root review of the bundled descriptors

A bundled descriptor's `launchRoot` states which installation its pinned
wrappers start. The launcher enforces that statement by comparing folders
before any wrapper runs and never reads the wrapper text, so each declaration
must be checked against the exact pinned bytes. This page records that review.

Reviewed 2026-12-12 against the wrapper bytes in the maintainer's runtime tree.
Each file was hashed and compared with the pin before it was read.

## Method

For every wrapper that a descriptor can run (Play, Diagnostic Play and Capture
use the launch wrapper; Record uses the recording wrapper; shader preparation
uses its task wrapper), the review checked:

1. Every path variable resolves to a fixed folder below `$HOME/Games`. No
   path is derived from `$0`, `BASH_SOURCE`, the working directory or
   `VI_INSTALLATION_ROOT`. `$0` appears only in usage messages.
2. No variable that sets a runtime path is reassigned per launch mode. The
   mode argument (`$1`) selects graphics settings only. The second argument
   is the game-build folder (`gameDirArg`), not the runtime.
3. The executable the wrapper starts is the descriptor's `binary` below
   `$HOME/Games`, which the launcher verifies. The Victory final, stage and
   hwrt descriptors share one wrapper; their fixed `VICTORY_EXP_BUILD` value
   selects an executable below the same tree, matching each `binary`.
4. No descriptor option variable redirects a path. CNF options are passed as
   arguments or numbers. Victory options choose between fixed folders below
   the same tree.

## Results

Registered runtimes, which are compiled into the launcher:

| Runtime | Wrapper | Pin | Launch root |
| --- | --- | --- | --- |
| cnf-v117-amd | `launch-cnf-v117.sh` (Play) | `abe19e8d…` | `{"home": "Games"}` verified |
| cnf-v117-amd | `launch-cnf-record.sh` (Record) | `51425f73…` | verified |
| cnf-v118-stream | `launch-cnf-v118-stream.sh` (Play) | `2ff38b02…` | `{"home": "Games"}` verified |
| cnf-v123-amd | `launch-cnf-v123.sh` (Play) | `ca3bb0b5…` | `{"home": "Games"}` verified |
| cnf-v123-amd | `launch-cnf-v123-record.sh` (Record) | `6b0801fc…` | verified |
| cnf-v124-amd | `launch-cnf-v124.sh` (Play) | `a592fc27…` | `{"home": "Games"}` verified |
| cnf-v124-amd | `launch-cnf-v124-record.sh` (Record) | `f6480a7b…` | verified |
| victory-hwrt | `launch-final-t14.sh` (Play) | `21584604…` | `{"home": "Games"}` verified |

Retired descriptor files, kept in the tree but not compiled into the launcher:

| Descriptor | Wrapper | Pin | Launch root |
| --- | --- | --- | --- |
| victory-base | `launch.sh` (Play, shader preparation) | `ba9362ea…` | `{"home": "Games"}` verified |
| victory-final | `launch-final-t14.sh` (Play) | `21584604…` | verified |
| victory-final | `launch-record.sh` (Record) | `d4a52cd1…` | verified |
| victory-stage | `launch-final-t14.sh` (Play) | `21584604…` | verified |
| cnf-481 | `launch-cnf.sh` (Play) | `7861a658…` | **none**: wrapper not obtainable |
| cnf-v116 | `launch-cnf-v116.sh` (Play) | `6f794d70…` | **none**: wrapper not obtainable |
| cnf-v116 | `launch-cnf-record.sh` (Record) | `6b00b684…` | **none**: local bytes differ from the pin |

The cnf-481 and cnf-v116 wrappers with these pins were not found on the
reviewer's system or in any git history, so their launch roots were not
inferred. A reviewed descriptor without `launchRoot` never launches. The
runtime card shows "VI Launcher could not verify which installation this
runtime's reviewed launch wrapper starts" before Play is offered, and the
launch is refused before any wrapper runs.

## Keeping this current

A test fails if any descriptor file declares a launch root other than the
ones above. A new or re-pinned wrapper needs a new review entry before its
descriptor may declare `launchRoot`.
