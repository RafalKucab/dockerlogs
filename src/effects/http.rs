use crate::{command::HttpCommand, message::Message};

pub(super) fn run(command: HttpCommand) -> Message {
    match command {
        HttpCommand::Send => Message::HttpResponded,
    }
}
