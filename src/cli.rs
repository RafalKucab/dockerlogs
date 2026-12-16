use crate::cli;
use anyhow::{Ok, Result, bail};
use std::{io::IsTerminal, process::exit};

pub const USAGE: &str = "\
Usage: dockerlogs [--stdin]

Shows `docker-compose logs -f` of the project in the current directory.

Options:
  --stdin, -     read logs from standard input instead, e.g.
                 docker-compose logs -f -t --no-color | dockerlogs --stdin
  --help, -h     show this help";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogSource {
    DockerCompose,
    Stdin,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Cli {
    Run(LogSource),
    Help,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Cli> {
    let mut source = LogSource::DockerCompose;
    for arg in args {
        match arg.as_str() {
            "--stdin" | "-" => source = LogSource::Stdin,
            "--help" | "-h" => return Ok(Cli::Help),
            other => bail!("unknown argument `{other}`\n\n{USAGE}"),
        }
    }
    Ok(Cli::Run(source))
}

pub fn get_source() -> anyhow::Result<LogSource> {
    let source = match cli::parse(std::env::args().skip(1))? {
        Cli::Run(source) => source,
        Cli::Help => {
            println!("{}", cli::USAGE);
            exit(1);
        }
    };
    if source == LogSource::Stdin && std::io::stdin().is_terminal() {
        bail!(
            "--stdin needs logs piped in, e.g.\n  docker-compose logs -f -t --no-color | dockerlogs --stdin"
        );
    }
    Ok(source)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str]) -> Result<Cli> {
        parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn runs_docker_compose_by_default() {
        assert_eq!(parse_args(&[]).unwrap(), Cli::Run(LogSource::DockerCompose));
    }

    #[test]
    fn reads_stdin_with_flag_or_dash() {
        assert_eq!(parse_args(&["--stdin"]).unwrap(), Cli::Run(LogSource::Stdin));
        assert_eq!(parse_args(&["-"]).unwrap(), Cli::Run(LogSource::Stdin));
    }

    #[test]
    fn help_wins() {
        assert_eq!(parse_args(&["--stdin", "-h"]).unwrap(), Cli::Help);
        assert_eq!(parse_args(&["--help"]).unwrap(), Cli::Help);
    }

    #[test]
    fn unknown_argument_is_an_error_with_usage() {
        let error = parse_args(&["--follow"]).unwrap_err().to_string();
        assert!(error.contains("unknown argument `--follow`"), "{error}");
        assert!(error.contains("Usage:"), "{error}");
    }
}
