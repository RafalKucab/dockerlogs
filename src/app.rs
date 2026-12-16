use anyhow::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{Event, KeyEventKind, poll, read},
};
use std::{sync::mpsc, thread};

use crate::{
    cli::LogSource,
    config::Config,
    docker,
    effects::Effects,
    message::Message,
    model::{Model, RunningState},
    update::update,
    view::view,
};

pub struct App {
    config: Config,
    source: LogSource,
    model: Model,
    effects: Effects,

    sender: mpsc::Sender<Message>,
    receiver: mpsc::Receiver<Message>,
}

impl App {
    pub fn new(config: Config, source: LogSource, model: Model) -> Self {
        // create communication channel
        let (sender, receiver) = mpsc::channel();

        Self {
            config,
            source,
            model,
            effects: Effects::new(sender.clone()),
            sender,
            receiver,
        }
    }

    pub fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        self.init_event_reader();
        let batch_size = self.config.log_batch_size;
        let mut child = match self.source {
            LogSource::DockerCompose => Some(docker::spawn_logger(self.sender.clone(), batch_size)?),
            LogSource::Stdin => {
                docker::spawn_stdin_reader(self.sender.clone(), batch_size);
                None
            }
        };

        terminal.draw(|frame| view(&self.model, frame))?;

        while self.model.running_state == RunningState::Running {
            // block until something happens (key, resize, log line) instead of spinning
            let message = self.receiver.recv()?;
            self.handle_message(message);

            // then handle everything else already queued, so a burst of log lines is one redraw
            while let Ok(message) = self.receiver.try_recv() {
                self.handle_message(message);
            }

            // render the current view
            terminal.draw(|frame| view(&self.model, frame))?;
        }

        if let Some(child) = &mut child {
            let _ = child.kill();
            let _ = child.wait();
        }

        Ok(())
    }

    fn handle_message(&mut self, message: Message) {
        for command in update(&mut self.model, message) {
            self.effects.run(command);
        }
    }

    fn init_event_reader(&self) {
        let sender = self.sender.clone();

        // handle keyboard, mouse, terminal resize, etc
        thread::spawn(move || {
            loop {
                // todo: make it configurable
                let timeout = std::time::Duration::from_millis(100);

                if poll(timeout).expect("Polling event failed") {
                    App::proccess_event(&sender, read());
                }
            }
        });
    }

    fn proccess_event(sender: &mpsc::Sender<Message>, event: std::io::Result<Event>) {
        match event.expect("Reading event failed") {
            Event::Key(key_event) if key_event.kind == KeyEventKind::Press => {
                sender.send(Message::KeyPressed(key_event))
            }
            Event::Resize(_, _) => sender.send(Message::Resize),
            _ => Ok(()),
        }
        .expect("Processing event failed")
    }
}
