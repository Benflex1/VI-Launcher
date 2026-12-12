# Synthetic mod end-to-end test

`host.c` is an independent Windows test host that imitates how the CNF
runtime treats its mods folder: top-level `*.dll` and `*.asi` files, loaded in
byte order of the file name. `plugin.c` is a harmless test plugin whose only
export writes one marker file into the directory the host passes in. Neither
contains or loads any part of a game.

The ignored Rust test
`mods::service::tests::synthetic_plugin_runs_only_in_the_isolated_modded_session`
builds both with MinGW-w64, imports the plugins as mods, grants consent,
deploys them, authorizes the launch against a synthetic verified contract
(test only; no runtime has one) and runs the host under Wine inside a
bubblewrap sandbox: the deployment read-only at `/app-cnf/mods`, every modded
state slot (saves, cache, shader cache, configuration, Wine prefix) bound from
`<data>/mod-state`. It then runs a vanilla session and checks that:

- the modded session loads the plugins in byte order and writes only to
  modded state;
- the vanilla session loads nothing and uses its own saves and prefix;
- neither session changes the other's saves or prefix, and the deployment
  still verifies afterwards.

```bash
cd src-tauri
cargo test --locked synthetic_plugin_runs_only -- --ignored
```

Requirements: `x86_64-w64-mingw32-gcc`, `wine` and `bwrap`. Binaries are built
into a temporary directory and never committed. Everything runs on synthetic
data, so no installation or save is touched.

## Plugin for real-runtime acceptance

`real-plugin.c` is the plugin for the joint real-runtime acceptance (see
the plan in `docs/MOD-MANAGEMENT-DESIGN.md`, Acceptance (M07)). It imports
only KERNEL32, exports nothing, hooks nothing and starts no thread. When
loaded, it appends one line to `%TEMP%\vi-test-plugin.log`:

```
vi-test-plugin pid=<pid> path=<where it was loaded from>
```

In a modded session `%TEMP%` lies in the isolated modded Wine prefix, so the
line shows that the plugin ran, from which deployment, and that it wrote
only modded state. A vanilla session must never produce it.

```bash
x86_64-w64-mingw32-gcc -shared -O2 -s -nostdlib -Wl,--entry,DllMain \
  -o vi-test-plugin.dll real-plugin.c -lkernel32
```

Build it fresh for each run; the binary is never committed.
