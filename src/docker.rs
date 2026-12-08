use anyhow::{Context, Result};
use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::mpsc::{self},
    thread,
};

use crate::message::Message;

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
