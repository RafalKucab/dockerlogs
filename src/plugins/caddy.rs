use serde::Deserialize;

use crate::plugins::{LogLevel, MessageParser, ParsedMessage};

// caddy JSON log: `{"level":"info","ts":...,"msg":"..."}`
#[derive(Debug, Deserialize)]
pub struct Caddy {
    pub level: LogLevel,
    pub msg: String,
}

impl MessageParser for Caddy {
    fn parse(message: &str) -> anyhow::Result<ParsedMessage> {
        let entity = serde_json::from_str::<Caddy>(message)?;

        Ok(ParsedMessage {
            level: entity.level,
            message: entity.msg,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_caddy_json() {
        let msg = r#"{"level":"warn","ts":1764756000.1,"logger":"http","msg":"slow"}"#;
        assert_eq!(Caddy::parse(msg).unwrap().level, LogLevel::Warn);
        assert_eq!(Caddy::parse(msg).unwrap().message, "slow");
    }

    #[test]
    fn rejects_plain_text() {
        assert!(Caddy::parse("GET / 200").is_err());
    }
}
