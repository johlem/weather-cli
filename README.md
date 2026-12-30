# weather-cli

The weather in your terminal, with ASCII art and a clear answer to "will it rain?".

```
$ weather --demo rain

      .--.       DEMO rain (made-up values) · Wednesday 13:15
   .-(    ).     Moderate rain
  (___.__)__)    6 °C (feels like 4 °C)
   ' ' ' ' '     Wind W 18 km/h
  ' ' ' ' '      0.3 mm in the last 15 min

  hour      13  14  15  16  17  18  19  20  21  22  23  00
  temp. °C   6   6   5   5   4   4   4   3   3   2   2   2
  rain      ▄▄  ▅▅  ▇▇  ▄▄  ▂▂  ··  ··  ··  ··  ··  ··  ··
  chance %  85  85  85  85  85   5   5   5   5   5   5   5

  → Rain until 18:00, heaviest around 15:00 (85% chance).
```

Drops multiply with intensity and slant with the wind from 25 km/h.

## Install

You need `curl` (it handles the HTTPS connection). No external Rust crates.

```sh
# NixOS / Nix
nix run github:johlem/weather-cli -- --demo rain
nix profile install github:johlem/weather-cli

# With Rust (1.74 or later)
cargo install --git https://github.com/johlem/weather-cli
```

## Getting started

```sh
weather --demo thunder                # offline trial, made-up values
weather list place luxembourg         # places with that name
weather edit place "luxembourg, LU"   # save your place
weather                               # that's it
```

Two letters after the comma mean a country first: `DE` is Germany, not Delaware.

## Commands

| Command | Short form | Role |
|---|---|---|
| `weather [PLACE]` | | now and the next hours (`show forecast`) |
| `weather show rain [PLACE]` | `rain` | will it rain, or snow? |
| `weather list place NAME` | `search` | places with that name |
| `weather edit place PLACE` | `default` | save your default place |
| `weather remove place` | | forget it (asks first, or `--yes`) |
| `weather show config` | | settings, and where each one comes from |
| `weather doctor` | | check curl, files and the service |
| `weather completion bash\|zsh\|fish` | | shell completion |

The short forms are permanent. `--dry-run` shows what `edit` and `remove` would do. All options: `weather --help`.

A word very close to a command is refused instead of being sent as a place name. For a place named like a command, put `--` first: `weather -- rain`.

Completion:

```sh
# bash, in ~/.bashrc
source <(weather completion bash)
# zsh, in ~/.zshrc
source <(weather completion zsh)
# fish
weather completion fish > ~/.config/fish/completions/weather.fish
```

## Exports and scripts

```sh
weather rain --next 3h -q && notify-send "Take an umbrella"
weather --json > weather.json
weather paris --hours 24 --output paris.csv      # the extension sets the format
weather list place luxembourg --format md
```

- Formats: `text`, `json`, `csv`, `md`, for the forecast, `show rain` and `list place`. `show config` and `doctor` have `text` and `json`.
- `--output` never replaces a file without `--force`.
- Each export says which place, when, with which options and whether data is missing. A CSV has no room for that: `--output paris.csv` also writes `paris.csv.meta.json`.
- Text cells that a spreadsheet would run as a formula are neutralized.
- The result goes to stdout; progress, notes and errors go to stderr. `--quiet` keeps only the errors and the exports asked for, `--verbose` shows the requests.

| Exit code | `show rain` | `doctor` | Others |
|---|---|---|---|
| 0 | rain or snow expected | all good | success |
| 1 | dry | problem found | |
| 2 | error, or missing data: the tool does not guess | error | error |
| 130 | interrupted | interrupted | interrupted |

Outside a terminal, the drawing and colors are dropped. `--art` keeps the drawing, `--color always` the colors.

## Reading the output

- Column "17" shows the rain falling **from 17:00 to 18:00**. Open-Meteo publishes the total for the preceding hour; `weather` shifts it for you.
- Precision is one hour: at 10:20, `--next 2h` checks the 10, 11 and 12 o'clock slots.
- `weather rain` decides on the expected amount, even when the probability is low; the sentence shows that probability.
- Below 0.1 mm per hour, the weather counts as dry.
- `?` marks missing data. It is never replaced by zero or estimated.
- Fixed scale, in mm per hour: `▂` < 0.5 · `▃` < 1 · `▄` < 2 · `▅` < 4 · `▇` < 8 · `█` above.

## Privacy and security

- No account, no key, no automatic geolocation.
- The place name and its coordinates rounded to two decimals (about 1 km) are sent to Open-Meteo, which also sees your IP address. Its terms say logs are deleted after 90 days.
- `weather doctor` asks the service about Berlin and 0,0, never about your place.
- `weather remove place` forgets the default place; past searches stay in the cache until you delete it.
- Cache in `~/.cache/weather-cli` (forecasts: 10 min), default place in `~/.config/weather-cli/place`, readable by you only.
- Offline, a forecast less than 6 h old is reused, with a warning.
- HTTPS only, limits on response size and time, control characters stripped from received text.

## Data and license

Data: [Open-Meteo.com](https://open-meteo.com/) (CC BY 4.0). The free API is for [non-commercial use](https://open-meteo.com/en/terms) only.

Code under the [Apache License 2.0](LICENSE). Keep the [NOTICE](NOTICE) file with any redistribution.

An independent project by [johlem.net](https://johlem.net)
