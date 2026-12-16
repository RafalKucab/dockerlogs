use std::{
    fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use parser_definition::DefinitionParser;

pub mod parser_definition;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LogLevel {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
    Fatal,
}

impl LogLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            LogLevel::Trace => "TRACE",
            LogLevel::Debug => "DEBUG",
            LogLevel::Info => "INFO",
            LogLevel::Warn => "WARN",
            LogLevel::Error => "ERROR",
            LogLevel::Fatal => "FATAL",
        }
    }

    // level names, case ignored
    pub fn from_name(name: &str) -> Option<Self> {
        let level = [
            Self::Trace,
            Self::Debug,
            Self::Info,
            Self::Warn,
            Self::Error,
            Self::Fatal,
        ]
        .into_iter()
        .find(|l| l.as_str().eq_ignore_ascii_case(name));

        // level exceptions
        level.or_else(|| match name.to_ascii_lowercase().as_str() {
            "warning" => Some(Self::Warn),
            // temporary for postgres logs
            "log" | "notice" => Some(Self::Info),
            "debug1" | "debug2" | "debug3" | "debug4" | "debug5" => Some(Self::Debug),
            "panic" => Some(Self::Fatal),
            _ => None,
        })
    }
}

#[derive(Debug, PartialEq)]
pub struct ParsedMessage {
    pub level: LogLevel,
    pub message: String,
}

const DEFINITIONS: &[&str] = &[
    include_str!("caddy.json"),
    include_str!("grafana.json"),
    include_str!("alloy.json"),
    include_str!("loki.json"),
    include_str!("prometheus.json"),
    include_str!("kafka.json"),
    include_str!("postgres.json"),
];

#[derive(Debug)]
pub struct Parsers(Vec<DefinitionParser>);

impl Parsers {
    #[cfg(test)]
    pub fn built_in() -> Self {
        Self(built_in())
    }

    // parses `message` with the first definition that applies to the container's `image` and matches
    pub fn parse(&self, image: Option<&str>, message: &str) -> Option<ParsedMessage> {
        self.0
            .iter()
            .filter(|parser| parser.applies_to(image))
            .find_map(|parser| parser.parse(message).ok())
    }
}

// user plugins from `$HOME/.config/dockerlogs/plugins/*.json` (in file name order), then the
// built-in ones, so user plugins win
pub fn load() -> Result<Parsers> {
    let mut parsers = match plugins_dir() {
        Some(dir) => load_dir(&dir)?,
        None => Vec::new(),
    };
    parsers.extend(built_in());
    Ok(Parsers(parsers))
}

fn plugins_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/dockerlogs/plugins"))
}

fn load_dir(dir: &Path) -> Result<Vec<DefinitionParser>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("failed to read {}", dir.display())),
    };

    let mut paths = Vec::new();
    for entry in entries {
        let path = entry
            .with_context(|| format!("failed to read {}", dir.display()))?
            .path();
        if path.is_file() && path.extension().is_some_and(|ext| ext == "json") {
            paths.push(path);
        }
    }
    paths.sort();

    paths
        .iter()
        .map(|path| {
            let json =
                fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
            DefinitionParser::from_json(&json).with_context(|| format!("invalid plugin {}", path.display()))
        })
        .collect()
}

fn built_in() -> Vec<DefinitionParser> {
    DEFINITIONS
        .iter()
        .map(|json| DefinitionParser::from_json(json).expect("built-in parser definition is invalid"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lazydlogs-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn built_in_definitions_are_valid() {
        assert_eq!(built_in().len(), DEFINITIONS.len());
    }

    // an alert definition like the one in `~/.config/dockerlogs/plugins`, plus the built-in ones
    fn with_alert() -> Parsers {
        let alert = r#"{"name":"alert","image":"iot_telemetry/alerts",
            "fields":{"message":"{message|error}","level":"{level}"}}"#;
        let mut parsers = vec![DefinitionParser::from_json(alert).unwrap()];
        parsers.extend(built_in());
        Parsers(parsers)
    }

    #[test]
    fn picks_definition_by_image() {
        let parsers = with_alert();
        let line = r#"{"level":"warn","message":"from alerts","msg":"from caddy"}"#;
        let message = |image| parsers.parse(image, line).map(|p| p.message);
        assert_eq!(
            message(Some("iot_telemetry/alerts:latest")).unwrap(),
            "from alerts"
        );
        assert_eq!(message(Some("caddy:2")).unwrap(), "from caddy");
        assert_eq!(message(Some("postgres:16")), None);
        assert_eq!(message(None), None);
    }

    #[test]
    fn parses_real_alerts_line() {
        let line = r#"{"timestamp":"2026-12-06T21:19:27.802053Z","level":"WARN","name":"Export.Failed.Exhausted","retries":3,"message":"OTLP export exhausted retries","target":"opentelemetry-otlp"}"#;
        let parsed = with_alert()
            .parse(Some("iot_telemetry/alerts:latest"), line)
            .unwrap();
        assert_eq!(parsed.level, LogLevel::Warn);
        assert_eq!(parsed.message, "OTLP export exhausted retries");
    }

    #[test]
    fn level_names_and_aliases() {
        assert_eq!(LogLevel::from_name("WARN"), Some(LogLevel::Warn));
        assert_eq!(LogLevel::from_name("Warning"), Some(LogLevel::Warn));
        assert_eq!(LogLevel::from_name("WARNING"), Some(LogLevel::Warn));
        assert_eq!(LogLevel::from_name("fatal"), Some(LogLevel::Fatal));
        assert_eq!(LogLevel::from_name("FATAL"), Some(LogLevel::Fatal));
        assert_eq!(LogLevel::from_name("info"), Some(LogLevel::Info));
        assert_eq!(LogLevel::from_name("loud"), None);
    }

    // lines taken from the running containers
    #[test]
    fn parses_real_text_logs() {
        let parsers = Parsers::built_in();
        let parse = |image, line| parsers.parse(Some(image), line).map(|p| (p.level, p.message));
        let cases = [
            (
                "grafana/grafana:latest",
                r#"logger=bleve-backend namespace=default group=folder.grafana.app resource=folders reason=search t=2026-12-10T11:36:45.914634012Z level=info msg="Building index using memory""#,
                LogLevel::Info,
                "Building index using memory",
            ),
            (
                "grafana/alloy:latest",
                r#"ts=2026-12-10T11:00:01.87069855Z level=info msg="now listening for http traffic" service=http addr=0.0.0.0:12345"#,
                LogLevel::Info,
                "now listening for http traffic",
            ),
            (
                "grafana/loki:latest",
                r#"level=error ts=2026-12-10T11:00:01.641291508Z caller=ratestore.go:110 msg="error getting ingester clients" err="empty ring""#,
                LogLevel::Error,
                "error getting ingester clients",
            ),
            (
                "prom/prometheus:latest",
                r#"time=2026-12-10T11:00:31.326Z level=INFO source=head.go:1601 msg="WAL checkpoint complete" component=tsdb first=6 last=9 duration=60.427625ms"#,
                LogLevel::Info,
                "WAL checkpoint complete",
            ),
            (
                "apache/kafka:latest",
                "[2026-12-10 11:00:36,511] INFO [GroupCoordinator id=1 topic=__consumer_offsets partition=0] Stabilized group order generation 1 with 1 members. (org.apache.kafka.coordinator.group.GroupMetadataManager)",
                LogLevel::Info,
                "[GroupCoordinator id=1 topic=__consumer_offsets partition=0] Stabilized group order generation 1 with 1 members.",
            ),
            (
                "apache/kafka:latest",
                "[2026-12-10 11:10:38,766] WARN Session expired (reason: timeout)",
                LogLevel::Warn,
                "Session expired (reason: timeout)",
            ),
        ];
        for (image, line, level, message) in cases {
            assert_eq!(parse(image, line), Some((level, message.to_string())), "{image}");
        }
        // kafka's startup script prints plain text
        assert_eq!(parse("apache/kafka:latest", "===> Configuring ..."), None);
    }

    // lines taken from the running postgres container
    #[test]
    fn parses_real_postgres_logs() {
        let parsers = Parsers::built_in();
        let parse = |line| {
            parsers
                .parse(Some("postgres:19"), line)
                .map(|p| (p.level, p.message))
        };
        let cases = [
            (
                "2026-12-12 21:29:22.898 UTC [1] LOG:  database system is ready to accept connections",
                LogLevel::Info,
                "database system is ready to accept connections",
            ),
            (
                r#"2026-12-14 20:25:02.707 UTC [4419] ERROR:  relation "lazydlogs_no_such_table" does not exist at character 15"#,
                LogLevel::Error,
                r#"relation "lazydlogs_no_such_table" does not exist at character 15"#,
            ),
            (
                r#"2026-12-14 20:25:02.769 UTC [4426] FATAL:  database "lazydlogs_no_such_db" does not exist"#,
                LogLevel::Fatal,
                r#"database "lazydlogs_no_such_db" does not exist"#,
            ),
            (
                "2026-12-14 20:25:02.818 UTC [4433] WARNING:  lazydlogs test warning",
                LogLevel::Warn,
                "lazydlogs test warning",
            ),
            // pg_ctl writes its progress dots right before the server's first line
            (
                "waiting for server to shut down....2026-12-12 21:29:22.772 UTC [53] LOG:  received fast shutdown request",
                LogLevel::Info,
                "received fast shutdown request",
            ),
            // with an empty `log_line_prefix`
            (
                "PANIC:  could not write to file",
                LogLevel::Fatal,
                "could not write to file",
            ),
            (
                "DEBUG3:  checkpointer updated shared memory",
                LogLevel::Debug,
                "checkpointer updated shared memory",
            ),
        ];
        for (line, level, message) in cases {
            assert_eq!(parse(line), Some((level, message.to_string())), "{line}");
        }

        // follow-up lines of a message and initdb's output stay as they are
        for line in [
            "2026-12-14 20:25:02.707 UTC [4419] STATEMENT:  SELECT * FROM lazydlogs_no_such_table;",
            "2026-12-14 20:25:02.818 UTC [4433] CONTEXT:  PL/pgSQL function inline_code_block line 1 at RAISE",
            "creating subdirectories ... ok",
            "initdb: warning: enabling \"trust\" authentication for local connections",
        ] {
            assert_eq!(parse(line), None, "{line}");
        }
    }

    #[test]
    fn missing_dir_is_not_an_error() {
        assert!(
            load_dir(Path::new("/nonexistent/lazydlogs/plugins"))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn loads_json_files_in_name_order() {
        let dir = temp_dir("load");
        let def =
            |msg: &str| format!(r#"{{"name":"{msg}","fields":{{"message":"{{{msg}}}","level":"{{lvl}}"}}}}"#);
        fs::write(dir.join("b.json"), def("second")).unwrap();
        fs::write(dir.join("a.json"), def("first")).unwrap();
        fs::write(dir.join("notes.txt"), "not a plugin").unwrap();

        let parsers = load_dir(&dir).unwrap();
        assert_eq!(parsers.len(), 2);
        let line = r#"{"lvl":"info","first":"from a","second":"from b"}"#;
        assert_eq!(parsers[0].parse(line).unwrap().message, "from a");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn invalid_file_names_the_path() {
        let dir = temp_dir("invalid");
        fs::write(dir.join("broken.json"), "{").unwrap();
        let err = format!("{:#}", load_dir(&dir).unwrap_err());
        assert!(err.contains("broken.json"), "{err}");
        fs::remove_dir_all(&dir).unwrap();
    }
}
