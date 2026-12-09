use crate::{app::App, model::Model};
use anyhow::Result;

mod app;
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

fn main() -> Result<()> {
    let config = config::load()?;
    let parsers = plugins::load()?;

    let model = Model::new(parsers, docker::list_containers()?);
    let mut app = App::new(config, model);
    let mut terminal = ratatui::init();

    let result = app.run(&mut terminal);
    ratatui::restore();

    result
}
