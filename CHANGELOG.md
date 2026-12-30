# Changelog

## Unreleased

Added
- Commands as verb + object: `show forecast`, `show rain`, `show config`, `list place`, `edit place`, `remove place`. `rain`, `search` and `default` remain as short forms.
- `doctor` and `completion bash|zsh|fish`.
- Exports: `--format text|json|csv|md`, `--output FILE`, `--force`. `show rain` and `list place` can now be exported.
- JSON: new `export` field (tool, version, date, command, options, complete or not). No field was renamed or removed.
- `--output FILE.csv` also writes `FILE.csv.meta.json` with the place, the source and the age of the data.
- `--quiet`, `--verbose`, `--timeout`, `--color`, `--dry-run`, `--yes`.
- Steps with elapsed time while waiting for the service.

Changed
- A typo in a command (`weather serach paris`) is refused instead of being sent as a place name.
- `show`, `list`, `edit` or `remove` alone is an error; for a place with that name: `weather -- list`.
- `doctor` and `completion` are now commands; for a place with that name: `weather -- doctor`.
- All mistakes on the command line are reported at once, and each error says how to fix it.
- `--art` is refused outside the forecast, where it had no effect. `--hours` too.
- A step longer than one second leaves a line on stderr, even outside a terminal.
