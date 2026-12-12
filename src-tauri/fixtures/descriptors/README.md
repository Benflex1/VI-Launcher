# Descriptor validator fixtures

Synthetic `vi-runtime.json` descriptors for `--validate-descriptor` and its
tests. None describes a real runtime. File names say the expected outcome:

| Prefix | Outcome |
| --- | --- |
| `valid-` | Accepted. Discovery also accepts it. |
| `warning-` | Accepted with a warning. |
| `invalid-` | Rejected with an error naming the problem. Discovery skips it. |

Try one:

```bash
cargo run --manifest-path src-tauri/Cargo.toml -- --validate-descriptor src-tauri/fixtures/descriptors/valid-user.json
```
