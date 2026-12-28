# Docker Compose log viewer

A terminal UI for browsing `docker-compose` logs, built with [ratatui](https://ratatui.rs).

It runs `docker-compose logs -f -t` in the current directory and shows the output as a live,
scrollable table with container, timestamp, log level and message columns.

## Features

- Live tail that follows new lines, or stays in place while you scroll back
- Filter by container and by log level
- Fuzzy search on the raw message text, with matches highlighted
- Toggle between the raw log line and the parsed message
- Parsers for JSON, logfmt and text logs to extract the level and message, with built-in ones
  for Caddy, Grafana, Alloy, Loki, Prometheus, Kafka and PostgreSQL
- Keeps the last 10,000 lines in memory

## Installation

`docker-compose` must be on your `PATH`.

### With the install script (macOS, Linux)

```sh
curl -fsSL https://raw.githubusercontent.com/RafalKucab/dockerlogs/main/install.sh | sh
```

The script picks the build for your system and architecture, downloads the latest release and
puts `dockerlogs` in `/usr/local/bin` if you can write there, or in `~/.local/bin` otherwise. It
tells you if that directory is not on your `PATH`. To choose the version or the directory:

```sh
curl -fsSL https://raw.githubusercontent.com/RafalKucab/dockerlogs/main/install.sh | VERSION=v0.0.2 INSTALL_DIR="$HOME/bin" sh
```

To read the script before running it, download it first:

```sh
curl -fsSLO https://raw.githubusercontent.com/RafalKucab/dockerlogs/main/install.sh
less install.sh
sh install.sh
```

Running the script again installs the latest release over the old one.

The script needs `curl` or `wget`. Without curl, fetch it with wget:

```sh
wget -qO- https://raw.githubusercontent.com/RafalKucab/dockerlogs/main/install.sh | sh
```

### Manual download

Download the archive for your system from the
[releases page](https://github.com/RafalKucab/dockerlogs/releases):

| System                | Archive                                                 |
| --------------------- | ------------------------------------------------------- |
| macOS (Apple Silicon) | `dockerlogs-<version>-aarch64-apple-darwin.tar.gz`      |
| macOS (Intel)         | `dockerlogs-<version>-x86_64-apple-darwin.tar.gz`       |
| Linux (x86_64)        | `dockerlogs-<version>-x86_64-unknown-linux-gnu.tar.gz`  |
| Linux (ARM64)         | `dockerlogs-<version>-aarch64-unknown-linux-gnu.tar.gz` |
| Windows (x86_64)      | `dockerlogs-<version>-x86_64-pc-windows-msvc.zip`       |

Unpack it and move `dockerlogs` (`dockerlogs.exe` on Windows) to a directory on your `PATH`.

If you downloaded the archive with a browser on macOS, the system may block the binary as coming
from an unidentified developer. Remove the quarantine flag to allow it:

```sh
xattr -d com.apple.quarantine /usr/local/bin/dockerlogs
```

### From source

With [Rust](https://rustup.rs) 1.85 or newer:

```sh
cargo install --git https://github.com/RafalKucab/dockerlogs
```

or from a clone of the repository:

```sh
cargo install --path .
```

Both put `dockerlogs` in `~/.cargo/bin`.

## Usage

Run it from a directory containing a `docker-compose.yml`:

```sh
dockerlogs
```

To read logs from standard input instead, pass `--stdin` (or `-`):

```sh
docker-compose logs -f -t --no-color | dockerlogs --stdin
```

Lines are expected in the `docker-compose logs` format, `container | timestamp message`, where the
timestamp (`-t`) is optional. Lines without a `container | ` prefix are shown as they are. Keys
still work, as they are read from the terminal. When the input ends, the lines stay on screen.

## Keys

| Key                              | Action                    |
| -------------------------------- | ------------------------- |
| `↑`/`k`, `↓`/`j`                 | scroll one line           |
| `PgUp`/`PgDn`, `Ctrl+u`/`Ctrl+d` | scroll one page           |
| `g` / `Home`                     | jump to top               |
| `G` / `End`                      | jump to bottom and follow |
| `c`                              | container filter          |
| `l`                              | log level filter          |
| `t`                              | toggle raw line / message |
| `w`                              | toggle line wrapping      |
| `/`                              | open search               |
| `q` / `Esc`                      | quit                      |

In the filter popups, use `↑`/`↓` (or `k`/`j`) to move, `space` to toggle and `Enter`/`Esc` to close.

In search, type to filter, use `←`/`→`, `Home`/`End` to move the cursor and `Esc` to close.

## Configuration

Settings are read at startup from `$HOME/.config/dockerlogs/config.json`. The file is optional,
and any setting left out keeps its default value. Unknown settings are an error.

```json
{
  "log_batch_size": 5
}
```

| Setting          | Default | Meaning                                                    |
|------------------|---------|------------------------------------------------------------|
| `log_batch_size` | `5`     | Most log lines sent to the view at once while logs stream. |

## Adding a log parser

Log parsers are described by definition files. A definition reads the message into keys
according to its `format`, then builds each target from a template that uses those keys:

```json
{
  "name": "caddy",
  "image": "caddy",
  "fields": {
    "message": "{logger}: {msg}",
    "level": "{level}"
  }
}
```

- `format`: how the message is read into keys (default `json`):
  - `json`: the message is a JSON object, its keys are used.
  - `logfmt`: `key=value key="quoted value"` pairs, as written by Grafana, Loki, Alloy and
    Prometheus. A key without `=` has the value `true`.
  - `regex`: the message must match `pattern`, and each named group (`(?<name>...)`) is a key.
    A group that takes no part in the match is missing. Templates may only use group names.
    See the [regex syntax](https://docs.rs/regex/latest/regex/#syntax).
- `message`: the text shown in the LOG column.
- `level`: must render to a log level name (trace, debug, info, warn, error, fatal), case
  ignored. `warning` is read as warn.

In templates, `{key}` inserts a value, `{a.b}` reads a nested key, `{a|b}` uses the first key
that is present and not `null` (e.g. `{message|error}`), and `{{` / `}}` are literal braces. Strings are inserted as-is, numbers and booleans as JSON. A message matches only if
every key used by the templates is present (and not `null`), so `{logger}` above would skip
lines without a `logger` key. Other keys are ignored.

A text log, like Kafka's, is parsed with a pattern (note the doubled backslashes in JSON):

```json
{
  "name": "kafka",
  "image": "apache/kafka",
  "format": "regex",
  "pattern": "^\\[(?<time>[^\\]]+)\\] (?<level>[A-Z]+) (?<message>.*?)(?: \\((?<logger>[\\w.$]+)\\))?$",
  "fields": {
    "message": "{message}",
    "level": "{level}"
  }
}
```

`image` limits the definition to containers running that image. It is compared without the tag
or registry, so `caddy` matches `caddy:2-alpine` and `docker.io/library/caddy:2`. Without
`image`, the definition is tried for every container. Images are read with `docker-compose ps -a`
at startup, and again in the background when a container with no known image shows up in the logs;
its earlier lines are then parsed again.

### Your own plugins

Put definition files (`*.json`) in `$HOME/.config/dockerlogs/plugins/`. They are loaded at
startup in file name order and tried before the built-in ones. If a file is invalid, application
exits with an error naming the file.

### Built-in plugins

Built-in definitions cover Caddy (JSON), Grafana, Alloy, Loki, Prometheus (logfmt), Kafka and
PostgreSQL (regex). They live in `src/plugins/` and are listed in `DEFINITIONS` in `src/plugins/mod.rs`.
They are embedded at build time.
