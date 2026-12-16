use crate::{app::App, model::Model};

mod app;
mod cli;
mod command;
mod config;
mod docker;
mod effects;
mod fuzzy;
mod input;
mod log_line;
mod message;
mod model;
mod plugins;
mod update;
mod view;

fn main() -> anyhow::Result<()> {
    let source = cli::get_source()?;
    let config = config::load()?;
    let parsers = plugins::load()?;

    let containers = docker::list_containers().unwrap_or_default();
    let model = Model::new(parsers, containers);
    let mut app = App::new(config, source, model);
    let mut terminal = ratatui::init();

    let result = app.run(&mut terminal);
    ratatui::restore();

    result
}
