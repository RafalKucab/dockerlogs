use crate::message::Message;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    io::{BufRead, BufReader, Read},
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
// streams `docker-compose logs -f`, sending lines in `LogsReceived` batches of up to `batch_size`
pub fn spawn_logger(sender: mpsc::Sender<Message>, batch_size: usize) -> Result<Child> {
    let mut child = Command::new("docker-compose")
        .args(["logs", "-f", "-t", "--no-color"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to start `docker-compose logs -f`")?;

    let stdout = child.stdout.take().context("no stdout from child")?;

    thread::spawn(move || forward_lines(BufReader::new(stdout), batch_size, &sender));

    Ok(child)
}

// reads piped logs, e.g. `docker-compose logs -f -t | dockerlogs --stdin`
pub fn spawn_stdin_reader(sender: mpsc::Sender<Message>, batch_size: usize) {
    thread::spawn(move || forward_lines(BufReader::new(std::io::stdin()), batch_size, &sender));
}

fn forward_lines<R: Read>(mut reader: BufReader<R>, batch_size: usize, sender: &mpsc::Sender<Message>) {
    let batch_size = batch_size.max(1);
    let mut batch = Vec::with_capacity(batch_size);
    let mut buffer = Vec::new();
    loop {
        buffer.clear();
        let done = matches!(reader.read_until(b'\n', &mut buffer), Ok(0) | Err(_));
        if !done {
            batch.push(String::from_utf8_lossy(&buffer).trim_end().to_string());
        }

        let flush = done || batch.len() >= batch_size || reader.buffer().is_empty();
        if flush && !batch.is_empty() {
            let lines = std::mem::replace(&mut batch, Vec::with_capacity(batch_size));
            if sender.send(Message::LogsReceived(lines)).is_err() {
                return;
            }
        }
        if done {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Chunks(std::collections::VecDeque<&'static str>);

    impl Read for Chunks {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let Some(chunk) = self.0.pop_front() else {
                return Ok(0);
            };
            buf[..chunk.len()].copy_from_slice(chunk.as_bytes());
            Ok(chunk.len())
        }
    }

    fn batches(chunks: &[&'static str], batch_size: usize) -> Vec<Vec<String>> {
        let (sender, receiver) = mpsc::channel();
        let reader = BufReader::new(Chunks(chunks.iter().copied().collect()));
        forward_lines(reader, batch_size, &sender);
        drop(sender);
        receiver
            .iter()
            .map(|message| match message {
                Message::LogsReceived(lines) => lines,
                other => panic!("unexpected {other:?}"),
            })
            .collect()
    }

    #[test]
    fn burst_is_sent_in_full_batches_and_the_rest_at_the_end() {
        let burst = "1\n2\n3\n4\n5\n6\n7\n";
        assert_eq!(
            batches(&[burst], 3),
            [vec!["1", "2", "3"], vec!["4", "5", "6"], vec!["7"]]
        );
    }

    #[test]
    fn lines_are_not_held_back_when_no_more_output_is_waiting() {
        // two lines, then the process goes quiet before the third: the first two go out at once
        assert_eq!(batches(&["a\nb\n", "c\n"], 5), [vec!["a", "b"], vec!["c"]]);
    }

    #[test]
    fn trims_line_endings_and_keeps_a_last_line_without_newline() {
        assert_eq!(batches(&["a\r\nb"], 5), [vec!["a", "b"]]);
    }

    #[test]
    fn batch_size_zero_is_treated_as_one() {
        assert_eq!(batches(&["a\nb\n"], 0), [vec!["a"], vec!["b"]]);
    }

    #[test]
    fn stops_when_the_receiver_is_gone() {
        let (sender, receiver) = mpsc::channel();
        drop(receiver);
        let reader = BufReader::new(Chunks(["a\n", "b\n"].into_iter().collect()));
        forward_lines(reader, 1, &sender); // returns instead of reading on
    }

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
