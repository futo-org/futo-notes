# Shell probes without quoting surprises

- Async probes: `just node-eval '<JS>' [arg ...]` (ES module, top-level `await`, args literal as
  `process.argv.slice(1)`; `tsx -e` is CommonJS). Multiline: a scratch `.mjs` via a **quoted** heredoc;
  double-quoted `node -e` lets the shell expand backticks and `$`.
- Wrap recursive callbacks (`rows.flatMap(row => scan(row))`): `flatMap(scan)` passes an index as the
  second argument.
- `rg -r` replaces output (`rg -rn` substitutes `n`); cross-check surprising results with a direct read.
- zsh: `status` is read-only (use `probe_result`); avoid `HOME`; cwd does not persist, so
  `(cd /path && cmd)`.
- Verification scripts use `set -e` (`pipefail` in Bash) and check install exit codes; workspace-root
  `pnpm add` needs `-w` and hides `ERR_PNPM_ADDING_TO_ROOT` otherwise.
- macOS Bash 3.2: no associative arrays, no GNU `timeout` (use `gtimeout` or Node `spawnSync`); call
  `/usr/bin/log` so a login-shell function cannot shadow it.
- `just check-svelte` for Svelte (targeted ESLint may ignore `.svelte`); YAML via `js-yaml` in
  `just node-eval`, not PyYAML; GitLab `!reference` needs GitLab CI lint; cargo-audit config uses
  `advisories.severity_threshold` while its JSON uses `settings.severity`.
