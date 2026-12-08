use crate::plugins::{self, LogLevel};

// parsed `docker-compose logs -t` line
// example: `name  | 2026-12-03T10:00:00.123456789Z message`
#[derive(Debug, PartialEq)]
pub struct LogLine {
    pub container: String,
    pub timestamp: String,
    pub message: String,
    pub level: Option<LogLevel>,
    pub parsed_message: Option<String>,
}

impl LogLine {
    pub fn parse(raw: &str) -> Self {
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

        let parsed = plugins::parse_message(message);

        Self {
            container: container.trim().to_string(),
            timestamp: format_timestamp(timestamp),
            message: message.to_string(),
            level: parsed.as_ref().map(|p| p.level),
            parsed_message: parsed.map(|p| p.message),
        }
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

    #[test]
    fn display_message_switches_between_raw_and_parsed() {
        let l = LogLine::parse(r#"caddy-1 | 2026-12-03T10:00:00.1Z {"level":"info","msg":"started"}"#);
        assert_eq!(l.display_message(true), r#"{"level":"info","msg":"started"}"#);
        assert_eq!(l.display_message(false), "started");
    }

    #[test]
    fn display_message_falls_back_to_raw_without_parser() {
        let l = LogLine::parse("web-1 | 2026-12-03T10:00:00.1Z plain text");
        assert_eq!(l.display_message(false), "plain text");
    }

    #[test]
    fn parses_full_line() {
        let l = LogLine::parse("web-1  | 2026-12-03T10:00:00.123456789Z GET / 200");
        assert_eq!(l.container, "web-1");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00.123");
        assert_eq!(l.message, "GET / 200");
    }

    #[test]
    fn keeps_pipes_in_message() {
        let l = LogLine::parse("db-1 | 2026-12-03T10:00:00.1Z a | b");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00.1");
        assert_eq!(l.message, "a | b");
    }

    #[test]
    fn empty_message() {
        let l = LogLine::parse("web-1  | 2026-12-03T10:00:00.123456789Z");
        assert_eq!(l.timestamp, "2026-12-03 10:00:00.123");
        assert_eq!(l.message, "");
    }

    #[test]
    fn no_timestamp() {
        let l = LogLine::parse("web-1  | hello world");
        assert_eq!(l.container, "web-1");
        assert_eq!(l.timestamp, "");
        assert_eq!(l.message, "hello world");
    }

    #[test]
    fn unparseable_goes_to_message() {
        let l = LogLine::parse("Attaching to web-1, db-1");
        assert_eq!(l.container, "");
        assert_eq!(l.message, "Attaching to web-1, db-1");
    }
}
