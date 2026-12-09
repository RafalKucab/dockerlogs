use crate::message::Message;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::mpsc::{self},
    thread,
};

// a container of the compose project, from `docker-compose ps -a --format json`
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Container {
    #[serde(rename = "ID")]
    pub id: String,
    pub name: String,
    pub service: String,
    pub project: String,
    pub image: String,
    // `running`, `exited`, `restarting`
    pub state: String,
    pub status: String,
    // `healthy`, `unhealthy`, `starting`, or empty when there is no health check
    #[serde(default)]
    pub health: String,
    #[serde(default)]
    pub exit_code: i64,
}

// run `docker-compose ps -a --format json` in the current directory, stopped containers included
pub fn list_containers() -> Result<Vec<Container>> {
    let output = Command::new("docker-compose")
        .args(["ps", "-a", "--format", "json"])
        .stdin(Stdio::null())
        .output()
        .context("failed to start `docker-compose ps`")?;

    ensure!(
        output.status.success(),
        "`docker-compose ps` failed: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    );

    parse_ps_output(&String::from_utf8_lossy(&output.stdout))
}

fn parse_ps_output(output: &str) -> Result<Vec<Container>> {
    let output = output.trim();
    if output.starts_with('[') {
        return serde_json::from_str(output).context("invalid `docker-compose ps` output");
    }
    output
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            serde_json::from_str(line).with_context(|| format!("invalid `docker-compose ps` line: {line}"))
        })
        .collect()
}

// launch new proccess to get docker logs
pub fn spawn_logger(sender: mpsc::Sender<Message>) -> Result<Child> {
    let mut child = Command::new("docker-compose")
        .args(["logs", "-f", "-t", "--no-color"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to start `docker-compose logs -f`")?;

    let stdout = child.stdout.take().context("no stdout from child")?;

    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut buffer = Vec::new();
        loop {
            buffer.clear();
            match reader.read_until(b'\n', &mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let line = String::from_utf8_lossy(&buffer).trim_end().to_string();
                    if sender.send(Message::LogsReceived(vec![line])).is_err() {
                        break;
                    }
                }
            }
        }
    });

    Ok(child)
}

#[cfg(test)]
mod tests {
    use super::*;

    // a real line from `docker-compose ps -a --format json` (compose 5.x), trimmed labels
    const LINE: &str = r#"{"Command":"\"/usr/local/bin/aler…\"","CreatedAt":"2026-12-02 14:46:52 +0100 CET","ExitCode":0,"Health":"","ID":"a4e044265d3c","Image":"iot/alerts:latest","Labels":"a=b","LocalVolumes":"0","Name":"alerts-1","Names":"alerts-1","Networks":"iot_default","Ports":"","Project":"iot","Publishers":[],"RunningFor":"5 days ago","Service":"alerts","Size":"0B","State":"running","Status":"Up 5 days"}"#;

    fn alerts() -> Container {
        Container {
            id: "a4e044265d3c".into(),
            name: "alerts-1".into(),
            service: "alerts".into(),
            project: "iot".into(),
            image: "iot/alerts:latest".into(),
            state: "running".into(),
            status: "Up 5 days".into(),
            health: String::new(),
            exit_code: 0,
        }
    }

    #[test]
    fn parses_one_object_per_line() {
        let db = LINE
            .replace("alerts-1", "db-1")
            .replace(r#""ExitCode":0"#, r#""ExitCode":137"#);
        let containers = parse_ps_output(&format!("{LINE}\n\n{db}\n")).unwrap();
        assert_eq!(containers.len(), 2);
        assert_eq!(containers[0], alerts());
        assert_eq!(containers[1].name, "db-1");
        assert_eq!(containers[1].exit_code, 137);
    }

    #[test]
    fn parses_json_array() {
        // older compose versions print a single JSON array
        assert_eq!(parse_ps_output(&format!("  [{LINE}]\n")).unwrap(), vec![alerts()]);
    }

    #[test]
    fn missing_optional_fields_default() {
        let line = LINE.replace(r#""ExitCode":0,"Health":"","#, "");
        let container = &parse_ps_output(&line).unwrap()[0];
        assert_eq!(container.health, "");
        assert_eq!(container.exit_code, 0);
    }

    #[test]
    fn empty_output_is_no_containers() {
        assert!(parse_ps_output("").unwrap().is_empty());
        assert!(parse_ps_output("\n  \n").unwrap().is_empty());
        assert!(parse_ps_output("[]").unwrap().is_empty());
    }

    #[test]
    fn invalid_output_is_an_error_naming_the_line() {
        let err = parse_ps_output("no configuration file provided").unwrap_err();
        assert!(
            format!("{err:#}").contains("no configuration file provided"),
            "{err:#}"
        );
        assert!(parse_ps_output(&format!("{LINE}\n{{broken")).is_err());
        assert!(parse_ps_output("[{broken").is_err());
    }

    #[test]
    fn missing_required_field_is_an_error() {
        assert!(parse_ps_output(&LINE.replace(r#""Image":"iot/alerts:latest","#, "")).is_err());
    }
}
