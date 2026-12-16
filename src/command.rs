// side effects requested by `update`, grouped by domain. `update` only describes them
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Docker(DockerCommand),
    #[allow(unused)]
    Http(HttpCommand),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DockerCommand {
    ListContainers,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpCommand {
    // TODO: implement http client
    #[allow(unused)]
    Send,
}
