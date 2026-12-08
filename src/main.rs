use anyhow::Result;

use crate::{app::App, model::Model};

mod app;
mod docker;
mod fuzzy;
mod input;
mod log_line;
mod message;
mod model;
mod plugins;
mod update;
mod view;

fn main() -> Result<()> {
    let model = Model::default();
    let mut app = App::new(model);
    let mut terminal = ratatui::init();

    let result = app.run(&mut terminal);
    ratatui::restore();

    result
}
