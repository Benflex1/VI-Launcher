# Synthetic mod fixtures

Test inputs for `src-tauri/src/mods`. They are synthetic: no real mod, plugin
binary, game file or third-party content is included, and the IDs do not refer
to published mods. Plugin files are generated in tests as a minimal PE header
with no code; nothing is ever loaded or executed.

| File | Purpose |
| --- | --- |
| `manifest-valid.json` | A complete `vi-mod.json` schema 1 manifest. |
| `manifest-unknown-field.json` | Rejected: unknown fields (here an installer command) are refused. |
| `manifest-invalid.json` | Rejected: newer schema, self-dependency, required-and-conflicting entry, non-HTTPS homepage. |
| `profile-conflicts.json` | A profile with a missing dependency, a declared incompatibility, a case-insensitive file collision, unknown compatibility and a disabled mod, with the expected analysis. |
