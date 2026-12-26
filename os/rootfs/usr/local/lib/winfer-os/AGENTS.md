<!-- Written by WinferOS; changes are lost when it's set up again. -->
# This machine runs WinferOS

A headless Debian 13 for coding agents only. A project's own instructions and the user's come before these.

- Commands here take milliseconds, each round trip to you takes seconds. Put searches, reads and edits
  that don't depend on each other into one command, and read whole files instead of slices.
- In JavaScript and TypeScript packages, `winfer-check` replaces running the test, type check, lint and
  format commands one by one. It runs the project's own tools at the same time and prints only failures,
  so its result counts as theirs: one passing run is enough, don't repeat the tools after it.
  - `winfer-check --fix` after an edit, in the same command as the edit: formats and lints the changed
    files, type checks, runs the tests related to the change. `--since <ref>` includes commits.
  - `winfer-check --all` for the whole package: when CI is red, or the task asks for all tests.
- Installed: `git`, `rg`, `fd`, `jq`, `node`, `npm`, `pnpm` and `yarn` (the version the project asks for),
  `python3`, `zip`, `patch`, `xxd`, `curl`.
- Just run what else you need: compilers, `make`, `cargo`, `go`, `java`, `php`, `ruby`, `pip`, `sqlite3`,
  `psql`, `gh`, `shellcheck`, `ffmpeg`, `pdftotext` and others install themselves on first use, in seconds.
  Any other Debian package, such as a library's headers: `winfer-install libssl-dev`. Neither needs root.
- A new worktree may already have `node_modules` or `target` from a sibling with the same lock file. If
  it's there, don't install again.
- Nothing asks questions or opens a pager or editor. There is no display and no Docker.
