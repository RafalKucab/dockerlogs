use anyhow::{Context, Result, anyhow, bail, ensure};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::plugins::{LogLevel, ParsedMessage};

// parser for log messages. the message is read into keys according to its format (JSON, logfmt or
// a regex with named groups), then each target is built from a template that pulls those keys,
// e.g. `"message": "{logger}: {msg}"`.
#[derive(Debug)]
pub struct DefinitionParser {
    image: Option<String>,
    format: Format,
    message: Template,
    level: Template,
}

#[derive(Debug)]
enum Format {
    Json,
    Logfmt,
    Regex(Regex),
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum FormatName {
    #[default]
    Json,
    Logfmt,
    Regex,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogDefinition {
    name: String,
    #[serde(default)]
    image: Option<String>,
    #[serde(default)]
    format: FormatName,
    #[serde(default)]
    pattern: Option<String>,
    fields: FieldsDefinition,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FieldsDefinition {
    message: String,
    level: String,
}

impl DefinitionParser {
    pub fn from_json(json: &str) -> Result<Self> {
        let def: LogDefinition = serde_json::from_str(json).context("invalid log definition")?;
        let template = |target: &str, source: &str| {
            Template::parse(source).with_context(|| format!("parser `{}`, target `{target}`", def.name))
        };

        let format = match (def.format, def.pattern.as_deref()) {
            (FormatName::Json, None) => Format::Json,
            (FormatName::Logfmt, None) => Format::Logfmt,
            (FormatName::Regex, Some(pattern)) => Format::Regex(
                Regex::new(pattern).with_context(|| format!("parser `{}`, invalid pattern", def.name))?,
            ),
            (FormatName::Regex, None) => bail!("parser `{}`: format `regex` needs a `pattern`", def.name),
            (_, Some(_)) => bail!(
                "parser `{}`: `pattern` is only used with format `regex`",
                def.name
            ),
        };
        let message = template("message", &def.fields.message)?;
        let level = template("level", &def.fields.level)?;

        if let Format::Regex(regex) = &format {
            let groups: Vec<&str> = regex.capture_names().flatten().collect();
            for path in message.keys().chain(level.keys()) {
                ensure!(
                    path.len() == 1 && groups.contains(&path[0].as_str()),
                    "parser `{}`: pattern has no group named `{}`",
                    def.name,
                    path.join(".")
                );
            }
        }

        Ok(Self {
            image: def.image.as_deref().map(image_repository).map(str::to_string),
            format,
            message,
            level,
        })
    }

    pub fn applies_to(&self, image: Option<&str>) -> bool {
        let Some(wanted) = &self.image else {
            return true;
        };
        let Some(image) = image else {
            return false;
        };
        let repository = image_repository(image);
        repository == wanted || repository.ends_with(&format!("/{wanted}"))
    }

    pub fn parse(&self, message: &str) -> Result<ParsedMessage> {
        let keys = match &self.format {
            Format::Json => parse_json(message)?,
            Format::Logfmt => parse_logfmt(message)?,
            Format::Regex(regex) => parse_regex(regex, message)?,
        };

        let level = self.level.render(&keys)?;
        Ok(ParsedMessage {
            level: LogLevel::from_name(&level).ok_or_else(|| anyhow!("`{level}` is not a log level"))?,
            message: self.message.render(&keys)?,
        })
    }
}

fn parse_json(message: &str) -> Result<Value> {
    let json: Value = serde_json::from_str(message)?;
    ensure!(json.is_object(), "not a JSON object");
    Ok(json)
}

// `key=value key="quoted value" flag` pairs, as written by Go's slog and go-kit/log. a key without
// `=` is `true`; when a key repeats, the first value wins.
fn parse_logfmt(line: &str) -> Result<Value> {
    let mut keys = Map::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.next_if(|c| c.is_whitespace()).is_some() {}
        if chars.peek().is_none() {
            break;
        }

        let mut key = String::new();
        while let Some(c) = chars.next_if(|c| !c.is_whitespace() && *c != '=') {
            key.push(c);
        }
        ensure!(!key.is_empty(), "logfmt: `=` without a key");

        let value = if chars.next_if_eq(&'=').is_none() {
            Value::Bool(true)
        } else if chars.next_if_eq(&'"').is_some() {
            let mut value = String::new();
            loop {
                match chars.next() {
                    Some('"') => break,
                    Some('\\') => match chars.next() {
                        Some('n') => value.push('\n'),
                        Some('t') => value.push('\t'),
                        Some(c) => value.push(c),
                        None => bail!("logfmt: unclosed quote"),
                    },
                    Some(c) => value.push(c),
                    None => bail!("logfmt: unclosed quote"),
                }
            }
            Value::String(value)
        } else {
            let mut value = String::new();
            while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
                value.push(c);
            }
            Value::String(value)
        };
        keys.entry(key).or_insert(value);
    }
    ensure!(!keys.is_empty(), "logfmt: no keys");
    Ok(Value::Object(keys))
}

fn parse_regex(regex: &Regex, message: &str) -> Result<Value> {
    let captures = regex
        .captures(message)
        .ok_or_else(|| anyhow!("does not match the pattern"))?;
    let groups = regex.capture_names().flatten().filter_map(|name| {
        let value = captures.name(name)?.as_str().to_string();
        Some((name.to_string(), Value::String(value)))
    });
    Ok(Value::Object(groups.collect()))
}

// image reference without tag or digest: `docker.io/library/caddy:2@sha256:..` -> `docker.io/library/caddy`.
// so a definition's `caddy` matches `caddy:2-alpine` and `docker.io/library/caddy:2`.
fn image_repository(image: &str) -> &str {
    let image = image.split_once('@').map_or(image, |(name, _)| name);
    let name_start = image.rfind('/').map_or(0, |i| i + 1);
    match image[name_start..].find(':') {
        Some(colon) => &image[..name_start + colon],
        None => image,
    }
}

// text with `{key}` placeholders. `{a.b}` reads a nested key, `{a|b}` uses the first of the keys
// that is present and not null; `{{` and `}}` are literal braces.
#[derive(Debug)]
struct Template(Vec<Part>);

#[derive(Debug)]
enum Part {
    Text(String),
    Key(Vec<Vec<String>>),
}

impl Template {
    fn parse(source: &str) -> Result<Self> {
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut chars = source.chars().peekable();

        while let Some(c) = chars.next() {
            match c {
                '{' if chars.next_if_eq(&'{').is_some() => text.push('{'),
                '}' if chars.next_if_eq(&'}').is_some() => text.push('}'),
                '{' => {
                    let mut key = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(c) => key.push(c),
                            None => bail!("unclosed `{{` in `{source}`"),
                        }
                    }
                    let alternatives: Vec<Vec<String>> = key
                        .split('|')
                        .map(|alt| alt.trim().split('.').map(str::to_string).collect())
                        .collect();
                    ensure!(
                        alternatives.iter().flatten().all(|p| !p.is_empty()),
                        "invalid key `{{{key}}}` in `{source}`"
                    );
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    parts.push(Part::Key(alternatives));
                }
                '}' => bail!("unmatched `}}` in `{source}`, use `}}}}` for a literal brace"),
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        ensure!(
            parts.iter().any(|p| matches!(p, Part::Key(_))),
            "`{source}` does not use any key"
        );
        Ok(Self(parts))
    }

    // every key path the template reads, fallbacks included
    fn keys(&self) -> impl Iterator<Item = &Vec<String>> {
        self.0.iter().flat_map(|part| match part {
            Part::Key(alternatives) => alternatives.as_slice(),
            Part::Text(_) => &[],
        })
    }

    fn render(&self, json: &Value) -> Result<String> {
        let mut out = String::new();
        for part in &self.0 {
            match part {
                Part::Text(text) => out.push_str(text),
                Part::Key(alternatives) => {
                    let value = alternatives
                        .iter()
                        .filter_map(|path| path.iter().try_fold(json, |value, key| value.get(key)))
                        .find(|value| !value.is_null())
                        .ok_or_else(|| {
                            let keys: Vec<String> = alternatives.iter().map(|p| p.join(".")).collect();
                            anyhow!("missing key `{}`", keys.join("|"))
                        })?;
                    match value {
                        Value::String(s) => out.push_str(s),
                        other => out.push_str(&other.to_string()),
                    }
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn caddy() -> DefinitionParser {
        DefinitionParser::from_json(include_str!("caddy.json")).unwrap()
    }

    fn parser(message: &str, level: &str) -> DefinitionParser {
        let def = serde_json::json!({"name": "t", "fields": {"message": message, "level": level}});
        DefinitionParser::from_json(&def.to_string()).unwrap()
    }

    #[test]
    fn parses_caddy_json() {
        let msg = r#"{"level":"warn","ts":1764756000.1,"logger":"http","msg":"slow"}"#;
        let parsed = caddy().parse(msg).unwrap();
        assert_eq!(parsed.level, LogLevel::Warn);
        assert_eq!(parsed.message, "slow");
    }

    #[test]
    fn level_is_case_insensitive() {
        let parsed = caddy().parse(r#"{"level":"ERROR","msg":"x"}"#).unwrap();
        assert_eq!(parsed.level, LogLevel::Error);
    }

    #[test]
    fn rejects_plain_text_and_missing_or_wrong_fields() {
        let p = caddy();
        assert!(p.parse("GET / 200").is_err());
        assert!(p.parse(r#"["level","msg"]"#).is_err());
        assert!(p.parse(r#"{"level":"info"}"#).is_err());
        assert!(p.parse(r#"{"level":"loud","msg":"x"}"#).is_err());
        assert!(p.parse(r#"{"level":"info","msg":null}"#).is_err());
    }

    #[test]
    fn combines_several_keys() {
        let p = parser("{logger}: {msg}", "{level}");
        let line = r#"{"level":"info","logger":"http","msg":"slow"}"#;
        assert_eq!(p.parse(line).unwrap().message, "http: slow");
        assert!(p.parse(r#"{"level":"info","msg":"no logger"}"#).is_err());
    }

    #[test]
    fn renders_text_numbers_nested_keys_and_escapes() {
        let p = parser("{{{request.method}}} {request.uri} -> {status}", "{level}");
        let line = r#"{"level":"info","status":404,"request":{"method":"GET","uri":"/x"}}"#;
        assert_eq!(p.parse(line).unwrap().message, "{GET} /x -> 404");
    }

    #[test]
    fn matches_image_without_tag_and_registry() {
        let caddy = caddy();
        assert!(caddy.applies_to(Some("caddy")));
        assert!(caddy.applies_to(Some("caddy:2-alpine")));
        assert!(caddy.applies_to(Some("docker.io/library/caddy:2@sha256:abc")));
        assert!(!caddy.applies_to(Some("caddyfile-tools:1")));
        assert!(!caddy.applies_to(Some("nginx:latest")));
        assert!(!caddy.applies_to(None));

        let with_port = DefinitionParser::from_json(
            r#"{"name":"t","image":"localhost:5000/team/app:1","fields":{"message":"{m}","level":"{l}"}}"#,
        )
        .unwrap();
        assert!(with_port.applies_to(Some("localhost:5000/team/app:2")));
        assert!(!with_port.applies_to(Some("team/app")));

        let any = parser("{m}", "{l}");
        assert!(any.applies_to(Some("nginx")));
        assert!(any.applies_to(None));
    }

    #[test]
    fn falls_back_to_next_key() {
        let p = parser("{message|error|nested.text}", "{level}");
        let msg = |line: &str| p.parse(line).map(|p| p.message).ok();
        assert_eq!(msg(r#"{"level":"info","message":"m","error":"e"}"#).unwrap(), "m");
        assert_eq!(msg(r#"{"level":"error","error":"e"}"#).unwrap(), "e");
        assert_eq!(
            msg(r#"{"level":"error","message":null,"error":"e"}"#).unwrap(),
            "e"
        );
        assert_eq!(msg(r#"{"level":"info","nested":{"text":"n"}}"#).unwrap(), "n");
        assert_eq!(msg(r#"{"level":"info","other":"x"}"#), None);
    }

    fn logfmt(message: &str, level: &str) -> DefinitionParser {
        let def = serde_json::json!({"name": "t", "format": "logfmt",
            "fields": {"message": message, "level": level}});
        DefinitionParser::from_json(&def.to_string()).unwrap()
    }

    fn regex(pattern: &str, message: &str) -> Result<DefinitionParser> {
        let def = serde_json::json!({"name": "t", "format": "regex", "pattern": pattern,
            "fields": {"message": message, "level": "{level}"}});
        DefinitionParser::from_json(&def.to_string())
    }

    #[test]
    fn reads_logfmt_values() {
        let keys = parse_logfmt(r#"a=1 b="two words" c="say \"hi\"\n" flag  d= e=x=y a=again"#).unwrap();
        assert_eq!(
            keys,
            serde_json::json!({"a": "1", "b": "two words", "c": "say \"hi\"\n", "flag": true,
                "d": "", "e": "x=y"})
        );
    }

    #[test]
    fn rejects_broken_logfmt() {
        assert!(parse_logfmt("").is_err());
        assert!(parse_logfmt("   ").is_err());
        assert!(parse_logfmt(r#"msg="unclosed"#).is_err());
        assert!(parse_logfmt("=value").is_err());
    }

    #[test]
    fn parses_logfmt_message() {
        let p = logfmt("{component}: {msg}", "{level}");
        let parsed = p
            .parse(r#"level=WARN component=tsdb msg="compact blocks" count=3"#)
            .unwrap();
        assert_eq!(parsed.level, LogLevel::Warn);
        assert_eq!(parsed.message, "tsdb: compact blocks");
        assert!(p.parse("level=info msg=no-component").is_err());
        assert!(p.parse("plain text line").is_err());
    }

    #[test]
    fn parses_with_regex_groups() {
        let p = regex(
            r"^(?<level>[A-Z]+) (?:\[(?<thread>\w+)\] )?(?<msg>.*)$",
            "{thread|level}: {msg}",
        )
        .unwrap();
        let parsed = p.parse("INFO [main] started").unwrap();
        assert_eq!(parsed.level, LogLevel::Info);
        assert_eq!(parsed.message, "main: started");
        // a group that did not take part in the match counts as missing
        assert_eq!(p.parse("ERROR failed").unwrap().message, "ERROR: failed");
        assert!(p.parse("lowercase line").is_err());
    }

    #[test]
    fn rejects_invalid_regex_definitions() {
        assert!(regex(r"(?<level>\w+ (?<msg>.*)", "{msg}").is_err());
        assert!(regex(r"(?<level>\w+) (?<msg>.*)", "{text}").is_err());
        assert!(regex(r"(?<level>\w+) (?<msg>.*)", "{msg.inner}").is_err());
        assert!(regex(r"(?<level>\w+) (?<msg>.*)", "{msg|text}").is_err());

        let invalid = |json: &str| DefinitionParser::from_json(json).is_err();
        assert!(invalid(
            r#"{"name":"t","format":"regex","fields":{"message":"{m}","level":"{l}"}}"#
        ));
        assert!(invalid(
            r#"{"name":"t","format":"logfmt","pattern":"(?<m>.*)","fields":{"message":"{m}","level":"{l}"}}"#
        ));
        assert!(invalid(
            r#"{"name":"t","format":"xml","fields":{"message":"{m}","level":"{l}"}}"#
        ));
    }

    #[test]
    fn rejects_invalid_definitions() {
        let invalid = |json: &str| DefinitionParser::from_json(json).is_err();
        assert!(invalid(r#"{"name":"t","fields":{"message":"{msg}"}}"#));
        assert!(invalid(
            r#"{"name":"t","fields":{"message":"{msg}","level":"{l}","x":"{y}"}}"#
        ));
        assert!(invalid(
            r#"{"name":"t","fields":{"message":"{msg","level":"{l}"}}"#
        ));
        assert!(invalid(
            r#"{"name":"t","fields":{"message":"msg}","level":"{l}"}}"#
        ));
        assert!(invalid(r#"{"name":"t","fields":{"message":"{}","level":"{l}"}}"#));
        assert!(invalid(
            r#"{"name":"t","fields":{"message":"no keys","level":"{l}"}}"#
        ));
        assert!(invalid(
            r#"{"name":"t","fields":{"message":"{a|}","level":"{l}"}}"#
        ));
        assert!(invalid(
            r#"{"name":"t","fields":{"message":"{a||b}","level":"{l}"}}"#
        ));
    }
}
