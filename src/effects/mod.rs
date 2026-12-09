use std::{sync::mpsc, thread};

use crate::{command::Command, message::Message};

pub mod docker;
mod http;

// runs the `Command`s returned by `update`
pub struct Effects {
    sender: mpsc::Sender<Message>,
}

impl Effects {
    pub fn new(sender: mpsc::Sender<Message>) -> Self {
        Self { sender }
    }

    // starts the command; its result arrives later as a `Message` on the channel
    pub fn run(&self, command: Command) {
        match command {
            Command::Docker(command) => self.spawn(move || docker::run(command)),
            Command::Http(command) => self.spawn(move || http::run(command)),
        }
    }

    // commands block, so each one runs off the UI thread
    fn spawn(&self, job: impl FnOnce() -> Message + Send + 'static) {
        let sender = self.sender.clone();
        thread::spawn(move || {
            let _ = sender.send(job());
        });
    }
}
