use serde::Deserialize;

pub mod caddy;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Trace => "TRACE",
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct ParsedMessage {
    pub level: LogLevel,
    pub message: String,
}

pub trait MessageParser {
    fn parse(message: &str) -> anyhow::Result<ParsedMessage>;
}

type ParseFn = fn(&str) -> anyhow::Result<ParsedMessage>;

const PARSERS: &[ParseFn] = &[caddy::Caddy::parse];

pub fn parse_message(message: &str) -> Option<ParsedMessage> {
    PARSERS.iter().find_map(|parse| parse(message).ok())
}
