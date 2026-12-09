# Docker Compose log viewer

A terminal UI for browsing `docker-compose` logs, built with [ratatui](https://ratatui.rs).

It runs `docker-compose logs -f -t` in the current directory and shows the output as a live,
scrollable table with container, timestamp, log level and message columns.

## Features

- Live tail that follows new lines, or stays in place while you scroll back
- Filter by container and by log level
- Fuzzy search on the raw message text, with matches highlighted
- Toggle between the raw log line and the parsed message
- Parsers for structured logs (currently Caddy's JSON logs) to extract the level and message
- Keeps the last 10,000 lines in memory

## Usage

Run it from a directory containing a `docker-compose.yml`:

```sh
cargo run --release
```

`docker-compose` must be on your `PATH`.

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

Parsers for JSON log messages are described by definition files. Each target is a template that
builds its value from keys of the JSON message:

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

- `message`: the text shown in the LOG column.
- `level`: must render to a log level name (trace, debug, info, warn, error), case ignored.

In templates, `{key}` inserts a value, `{a.b}` reads a nested key, `{a|b}` uses the first key
that is present and not `null` (e.g. `{message|error}`), and `{{` / `}}` are literal braces. Strings are inserted as-is, numbers and booleans as JSON. A message matches only if
every key used by the templates is present (and not `null`), so `{logger}` above would skip
lines without a `logger` key. Other keys are ignored.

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

Built-in definitions live in `src/plugins/` and are listed in `DEFINITIONS` in `src/plugins/mod.rs`.
They are embedded at build time.
