# Taste

- Wants work isolated on a dedicated branch with logically separated commits, shipped as a draft PR rather than a ready one, never auto-publishing a release or auto-merging, and expects approval to be requested before privileged or destructive operations. Confidence: 0.8
- Requires verification and reproduction to run against isolated HOME/XDG directories and disposable/synthetic fixtures, and forbids touching or modifying real runtime installations, game files, saves or active launcher configuration. Confidence: 0.7
- Never wants a `Co-authored-by` trailer (or similar attribution trailers) added to commit messages. Confidence: 0.95
- Prefers behaviour-focused tests that assert on roles, labels, visible text and backend call arguments, explicitly avoiding brittle snapshot tests and coverage-percentage targets. Confidence: 0.75
