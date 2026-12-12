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
