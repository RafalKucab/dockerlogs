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

## Adding a log parser

Parsers live in `src/plugins/`. Implement the `MessageParser` trait and register the parser in the
`PARSERS` list in `src/plugins/mod.rs`. The first parser that succeeds sets the line's level and message.
