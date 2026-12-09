use anyhow::Result;
use ratatui::{
    DefaultTerminal,
    crossterm::event::{Event, KeyEventKind, poll, read},
};
use std::{sync::mpsc, thread};

use crate::{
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
    model: Model,
    effects: Effects,

    sender: mpsc::Sender<Message>,
    receiver: mpsc::Receiver<Message>,
}

impl App {
    pub fn new(config: Config, model: Model) -> Self {
        // create communication channel
        let (sender, receiver) = mpsc::channel();

        Self {
            config,
            model,
            effects: Effects::new(sender.clone()),
            sender,
            receiver,
        }
    }

    pub fn run(&mut self, termial: &mut DefaultTerminal) -> Result<()> {
        self.init_event_reader();
        let mut child = docker::spawn_logger(self.sender.clone(), self.config.log_batch_size)?;

        termial.draw(|frame| view(&(&self).model, frame))?;

        while self.model.running_state == RunningState::Running {
            // block until something happens (key, resize, log line) instead of spinning
            let message = self.receiver.recv()?;
            self.handle_message(message);

            // then handle everything else already queued, so a burst of log lines is one redraw
            while let Ok(message) = self.receiver.try_recv() {
                self.handle_message(message);
            }

            // render the current view
            termial.draw(|frame| view(&(&self).model, frame))?;
        }

        let _ = child.kill();
        let _ = child.wait();

        Ok(())
    }

    fn handle_message(&mut self, message: Message) {
        for command in update(&mut self.model, message) {
            self.effects.run(command);
        }
    }

    fn init_event_reader(&self) {
        let sender = self.sender.clone();

        // handle keyboard, mouse, termial resize, etc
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
