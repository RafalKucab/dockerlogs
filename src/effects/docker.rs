use crate::{command::DockerCommand, docker::list_containers, message::Message};

pub(super) fn run(command: DockerCommand) -> Message {
    match command {
        DockerCommand::ListContainers => Message::ContainersListed(list_containers().unwrap_or_default()),
    }
}
