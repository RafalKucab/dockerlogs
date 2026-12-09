use std::collections::HashMap;

use crate::plugins::{LogLevel, Parsers};

// parsed `docker-compose logs -t` line
// example: `name  | 2026-12-03T10:00:00.123456789Z message`
#[derive(Debug, PartialEq)]
pub struct LogLine {
    pub container: String,
    pub timestamp: String,
    // raw message
    pub message: String,
    // filled after parsing
    pub level: Option<LogLevel>,
    pub parsed_message: Option<String>,
}

impl LogLine {
    pub fn parse(raw: &str, parsers: &Parsers, images: &HashMap<String, String>) -> Self {
        let Some((container, rest)) = raw.split_once(" | ") else {
            return Self {
                container: String::new(),
                timestamp: String::new(),
                message: raw.to_string(),
                level: None,
                parsed_message: None,
            };
        };

        let (timestamp, message) = match rest.split_once(' ') {
            Some((ts, msg)) if is_timestamp(ts) => (ts, msg),
            None if is_timestamp(rest) => (rest, ""),
            _ => ("", rest),
        };

        let container = container.trim();
        let image = images.get(container).map(String::as_str);
        let parsed = parsers.parse(image, message);

        Self {
            container: container.to_string(),
            timestamp: format_timestamp(timestamp),
            message: message.to_string(),
            level: parsed.as_ref().map(|p| p.level),
            parsed_message: parsed.map(|p| p.message),
        }
    }

    // parses the message again, e.g. once the container's image is known
    pub fn reparse(&mut self, parsers: &Parsers, image: Option<&str>) {
        let parsed = parsers.parse(image, &self.message);
        self.level = parsed.as_ref().map(|p| p.level);
        self.parsed_message = parsed.map(|p| p.message);
    }

    // text for the LOG column: raw message, or the parsed one when available.
    pub fn display_message(&self, raw: bool) -> &str {
        match &self.parsed_message {
            Some(parsed) if !raw => parsed,
            _ => &self.message,
        }
    }
}

fn is_timestamp(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 19 && b[4] == b'-' && b[7] == b'-' && b[10] == b'T' && b[13] == b':'
}

// `2026-12-03T10:00:00.123456789Z` -> `2026-12-03 10:00:00.123`
fn format_timestamp(ts: &str) -> String {
    let ts = ts.trim_end_matches('Z');
    ts.get(..23).unwrap_or(ts).replacen('T', " ", 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(raw: &str) -> LogLine {
        LogLine::parse(
            raw,
            &Parsers::built_in(),
            &HashMap::from([("caddy-1".to_string(), "caddy:2".to_string())]),
        )
    }

    const CADDY_JSON: &str = r#"{"level":"info","msg":"started"}"#;

    #[test]
    fn display_message_switches_between_raw_and_parsed() {
        let l = parse(&format!("caddy-1 | 2026-12-03T10:00:00.1Z {CADDY_JSON}"));
        assert_eq!(l.level, Some(LogLevel::Info));
        assert_eq!(l.parsed_message.as_deref(), Some("started"));
        assert_eq!(l.display_message(true), CADDY_JSON);
        assert_eq!(l.display_message(false), "started");
    }

    #[test]
    fn looks_up_image_by_trimmed_container_name() {
        // docker-compose pads names to the widest one
        let l = parse(&format!("caddy-1     | 2026-12-03T10:00:00.1Z {CADDY_JSON}"));
        assert_eq!(l.container, "caddy-1");
        assert_eq!(l.level, Some(LogLevel::Info));
    }

    #[test]
    fn reparse_fills_in_once_image_is_known() {
        let parsers = Parsers::built_in();
        let raw = format!("web-1 | 2026-12-03T10:00:00.1Z {CADDY_JSON}");
        let mut l = LogLine::parse(&raw, &parsers, &HashMap::new());
        assert_eq!((l.level, l.parsed_message.as_deref()), (None, None));

        l.reparse(&parsers, Some("caddy:2"));
        assert_eq!(l.level, Some(LogLevel::Info));
        assert_eq!(l.parsed_message.as_deref(), Some("started"));
    }

    #[test]
    fn reparse_clears_when_no_definition_applies() {
        let mut l = parse(&format!("caddy-1 | 2026-12-03T10:00:00.1Z {CADDY_JSON}"));
        l.reparse(&Parsers::built_in(), Some("nginx:latest"));
        assert_eq!(l.level, None);
        assert_eq!(l.parsed_message, None);
        assert_eq!(l.display_message(false), CADDY_JSON);
    }

    #[test]
    fn uses_parser_only_for_matching_image() {
        let l = parse(r#"web-1 | 2026-12-03T10:00:00.1Z {"level":"info","msg":"started"}"#);
        assert_eq!(l.level, None);
        assert_eq!(l.display_message(false), r#"{"level":"info","msg":"started"}"#);
    }

    #[test]
    fn display_message_falls_back_to_raw_without_parser() {
        let l = parse("web-1 | 2026-12-03T10:00:00.1Z plain text");
        assert_eq!(l.display_message(false), "plain text");
    }

    #[test]
    fn parses_full_line() {
        let l = parse("web-1  | 2026-12-03T10:00:00.123456789Z GET / 200");
        assert_eq!(l.container, "web-1");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00.123");
        assert_eq!(l.message, "GET / 200");
    }

    #[test]
    fn keeps_pipes_in_message() {
        let l = parse("db-1 | 2026-12-03T10:00:00.1Z a | b");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00.1");
        assert_eq!(l.message, "a | b");
    }

    #[test]
    fn empty_message() {
        let l = parse("web-1  | 2026-12-03T10:00:00.123456789Z");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00.123");
        assert_eq!(l.message, "");
    }

    #[test]
    fn timestamp_without_fraction() {
        let l = parse("web-1 | 2026-12-03T10:00:00Z GET / 200");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00");
        assert_eq!(l.message, "GET / 200");
    }

    #[test]
    fn timestamp_with_offset_is_cut_to_milliseconds() {
        let l = parse("web-1 | 2026-12-03T10:00:00.123456+01:00 GET / 200");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00.123");
        assert_eq!(l.message, "GET / 200");
    }

    #[test]
    fn single_word_without_timestamp() {
        let l = parse("web-1 | hello");
        assert_eq!(l.container, "web-1");
        assert_eq!(l.timestamp, "");
        assert_eq!(l.message, "hello");
    }

    #[test]
    fn no_timestamp() {
        let l = parse("web-1  | hello world");
        assert_eq!(l.container, "web-1");
        assert_eq!(l.timestamp, "");
        assert_eq!(l.message, "hello world");
    }

    #[test]
    fn unparseable_goes_to_message() {
        let l = parse("Attaching to web-1, db-1");
        assert_eq!(l.container, "");
        assert_eq!(l.message, "Attaching to web-1, db-1");
    }
}
