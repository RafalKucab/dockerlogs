use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::Value;

use crate::plugins::{LogLevel, ParsedMessage};

// parser for JSON log messages. each target is built from a template that pulls keys out of
// the JSON message, e.g. `"message": "{logger}: {msg}"`.
#[derive(Debug)]
pub struct DefinitionParser {
    image: Option<String>,
    message: Template,
    level: Template,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LogDefinition {
    name: String,
    #[serde(default)]
    image: Option<String>,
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

        Ok(Self {
            image: def.image.as_deref().map(image_repository).map(str::to_string),
            message: template("message", &def.fields.message)?,
            level: template("level", &def.fields.level)?,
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
        let json: Value = serde_json::from_str(message)?;
        ensure!(json.is_object(), "not a JSON object");

        let level = self.level.render(&json)?;
        Ok(ParsedMessage {
            level: LogLevel::from_name(&level).ok_or_else(|| anyhow!("`{level}` is not a log level"))?,
            message: self.message.render(&json)?,
        })
    }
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
