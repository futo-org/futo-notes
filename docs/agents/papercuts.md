# Papercuts workflow

File tooling friction without stopping the task and without fix-and-forget:
`papercuts add "<what happened and what would have prevented it>" --tag <area>` (`cargo install
papercuts` if missing; if that fails, report and continue). `--severity major` for a time sink,
`blocker` for a hard wall; never attach raw environment dumps. `.papercuts.jsonl` is committed.

A Monday 06:30 headless session fixes up to five tooling-shaped entries and opens one draft MR
(`scripts/papercut-sweep/README.md`; `just orient` shows the last run).

Recurring shell traps: [shell probes](shell-probes.md).
