use crate::{
    command::{Command, DockerCommand},
    docker::Container,
    input::TextInput,
    log_line::LogLine,
    message::{Message, SearchEdit},
    model::{
        DisplayMode::{self, ContainerFilter, LogLevelFilter},
        MAX_LINES, Model, RunningState,
    },
};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{collections::HashSet, hash::Hash};

pub fn update(model: &mut Model, msg: Message) -> Vec<Command> {
    let mut commands = Vec::new();
    let mut next = Some(msg);
    while let Some(msg) = next {
        next = handle(model, msg, &mut commands);
    }
    commands
}

fn handle(model: &mut Model, msg: Message, commands: &mut Vec<Command>) -> Option<Message> {
    match msg {
        Message::Quit => quit(model),
        Message::LogsReceived(raw_lines) => receive_logs(model, raw_lines, commands),
        Message::ContainersListed(containers) => containers_listed(model, containers, commands),
        Message::HttpResponded => None,
        Message::KeyPressed(event) => handle_key_event(model, &event),
        Message::Resize => None,

        Message::ScrollUp(n) => {
            model.scroll_back = (model.scroll_back + n).min(model.visible_count());
            None
        }
        Message::ScrollDown(n) => {
            model.scroll_back = model.scroll_back.saturating_sub(n);
            None
        }
        Message::ScrollTop => {
            model.scroll_back = model.visible_count();
            None
        }
        Message::Follow => {
            model.scroll_back = 0;
            None
        }
        Message::ToggleRawLog => {
            model.raw_log = !model.raw_log;
            None
        }
        Message::ToggleWrap => {
            model.wrap_lines = !model.wrap_lines;
            None
        }

        Message::OpenContainerPopup => open_container_popup(model),
        Message::OpenLogLevelPopup => open_log_level_popup(model),
        Message::ClosePopup => close_popup(model),
        Message::PopupCursorUp => move_popup_cursor(model, -1),
        Message::PopupCursorDown => move_popup_cursor(model, 1),
        Message::PopupToggle => popup_toggle(model),

        Message::OpenSearch => open_search_edit(model),
        Message::CloseSearch => close_search_edit(model),
        Message::SearchEdit(edit) => apply_search_edit(model, edit),
    }
}

fn handle_key_event(model: &mut Model, key: &KeyEvent) -> Option<Message> {
    if model.display_popup.is_some() {
        popup_key(key)
    } else if model.search.is_some() {
        search_key(key)
    } else {
        normal_key(key)
    }
}

fn normal_key(key: &KeyEvent) -> Option<Message> {
    let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
    match key.code {
        KeyCode::Char('q') | KeyCode::Esc => Some(Message::Quit),
        KeyCode::Char('/') => Some(Message::OpenSearch),
        KeyCode::Char('c') => Some(Message::OpenContainerPopup),
        KeyCode::Char('l') => Some(Message::OpenLogLevelPopup),
        KeyCode::Char('t') => Some(Message::ToggleRawLog),
        KeyCode::Char('w') => Some(Message::ToggleWrap),
        KeyCode::Up | KeyCode::Char('k') => Some(Message::ScrollUp(1)),
        KeyCode::Down | KeyCode::Char('j') => Some(Message::ScrollDown(1)),
        KeyCode::PageUp => Some(Message::ScrollUp(20)),
        KeyCode::PageDown => Some(Message::ScrollDown(20)),
        KeyCode::Char('u') if ctrl => Some(Message::ScrollUp(20)),
        KeyCode::Char('d') if ctrl => Some(Message::ScrollDown(20)),
        KeyCode::Char('g') | KeyCode::Home => Some(Message::ScrollTop),
        KeyCode::Char('G') | KeyCode::End => Some(Message::Follow),
        _ => None,
    }
}

fn popup_key(key: &KeyEvent) -> Option<Message> {
    match key.code {
        KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') => Some(Message::ClosePopup),
        KeyCode::Up | KeyCode::Char('k') => Some(Message::PopupCursorUp),
        KeyCode::Down | KeyCode::Char('j') => Some(Message::PopupCursorDown),
        KeyCode::Char(' ') => Some(Message::PopupToggle),
        _ => None,
    }
}

fn search_key(key: &KeyEvent) -> Option<Message> {
    let edit = match key.code {
        KeyCode::Esc => return Some(Message::CloseSearch),
        KeyCode::Char(c) => SearchEdit::Insert(c),
        KeyCode::Backspace => SearchEdit::Backspace,
        KeyCode::Delete => SearchEdit::Delete,
        KeyCode::Left => SearchEdit::Left,
        KeyCode::Right => SearchEdit::Right,
        KeyCode::Home => SearchEdit::Home,
        KeyCode::End => SearchEdit::End,
        _ => return None,
    };
    Some(Message::SearchEdit(edit))
}

fn quit(model: &mut Model) -> Option<Message> {
    model.running_state = RunningState::Done;
    None
}

fn receive_logs(model: &mut Model, raw_lines: Vec<String>, commands: &mut Vec<Command>) -> Option<Message> {
    for raw in raw_lines {
        let line = LogLine::parse(&raw, &model.parsers, model.container_images_state.images());
        if !line.container.is_empty() && !model.all_containers.contains(&line.container) {
            model.all_containers.insert(line.container.clone());
        }
        if let Some(level) = line.level {
            model.all_levels.insert(level);
        }
        if model.scroll_back > 0 && model.matches(&line) {
            model.scroll_back += 1;
        }
        model.lines.push(line);
    }
    if model.lines.len() > MAX_LINES {
        let excess = model.lines.len() - MAX_LINES;
        model.lines.drain(..excess);
    }
    model.scroll_back = model.scroll_back.min(model.visible_count());
    refresh_container_images(model, commands);
    None
}

fn refresh_container_images(model: &mut Model, commands: &mut Vec<Command>) {
    if model.container_images_state.start_refresh(&model.all_containers) {
        commands.push(Command::Docker(DockerCommand::ListContainers));
    }
}

fn containers_listed(
    model: &mut Model,
    containers: Vec<Container>,
    commands: &mut Vec<Command>,
) -> Option<Message> {
    let changed = model.container_images_state.finish_refresh(containers);

    // reparse lines without a definition
    for line in model.lines.iter_mut().filter(|l| changed.contains(&l.container)) {
        line.reparse(
            &model.parsers,
            model.container_images_state.image_of(&line.container),
        );
        if let Some(level) = line.level {
            model.all_levels.insert(level);
        }
    }
    model.scroll_back = model.scroll_back.min(model.visible_count());

    // containers that showed up in the logs while the refresh was running get one more
    refresh_container_images(model, commands);
    None
}

fn open_container_popup(model: &mut Model) -> Option<Message> {
    model.display_popup = Some(DisplayMode::ContainerFilter { cursor: 0 });
    None
}

fn open_log_level_popup(model: &mut Model) -> Option<Message> {
    model.display_popup = Some(DisplayMode::LogLevelFilter { cursor: 0 });
    None
}

fn close_popup(model: &mut Model) -> Option<Message> {
    model.display_popup = None;
    None
}

fn move_popup_cursor(model: &mut Model, delta: isize) -> Option<Message> {
    match model.display_popup? {
        DisplayMode::ContainerFilter { cursor } => {
            let max = model.all_containers.len().saturating_sub(1) as isize;

            model.display_popup = Some(DisplayMode::ContainerFilter {
                cursor: (cursor as isize + delta).clamp(0, max) as usize,
            });
        }
        DisplayMode::LogLevelFilter { cursor } => {
            let max = model.all_levels.len().saturating_sub(1) as isize;

            model.display_popup = Some(DisplayMode::LogLevelFilter {
                cursor: (cursor as isize + delta).clamp(0, max) as usize,
            });
        }
    }
    None
}

fn popup_toggle(model: &mut Model) -> Option<Message> {
    match model.display_popup? {
        ContainerFilter { cursor } => {
            let name = model.all_containers.iter().nth(cursor).cloned()?;
            toggle(&mut model.filtered_containers, name);
        }
        LogLevelFilter { cursor } => {
            let level = model.all_levels.iter().nth(cursor).copied()?;
            toggle(&mut model.filtered_levels, level);
        }
    }
    Some(Message::Follow)
}

fn open_search_edit(model: &mut Model) -> Option<Message> {
    model.search = Some(TextInput::default());
    None
}

fn close_search_edit(model: &mut Model) -> Option<Message> {
    model.search = None;
    Some(Message::Follow)
}

fn apply_search_edit(model: &mut Model, edit: SearchEdit) -> Option<Message> {
    let search = model.search.as_mut()?;
    match edit {
        SearchEdit::Insert(c) => search.insert(c),
        SearchEdit::Backspace => search.backspace(),
        SearchEdit::Delete => search.delete(),
        SearchEdit::Left => search.left(),
        SearchEdit::Right => search.right(),
        SearchEdit::Home => search.home(),
        SearchEdit::End => search.end(),
    }
    // the filtered view changed, so the old scroll position no longer points at the same lines
    Some(Message::Follow)
}

fn toggle<T: Eq + Hash>(set: &mut HashSet<T>, value: T) {
    if !set.remove(&value) {
        set.insert(value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::ContainerImageState, plugins::Parsers};

    const CADDY_LINE: &str = r#"web-1 | 2026-12-03T10:00:00.1Z {"level":"warn","msg":"slow"}"#;
    const LIST: Command = Command::Docker(DockerCommand::ListContainers);

    fn container(name: &str, image: &str) -> Container {
        Container {
            id: String::new(),
            name: name.into(),
            service: String::new(),
            project: String::new(),
            image: image.into(),
            state: "running".into(),
            status: String::new(),
            health: String::new(),
            exit_code: 0,
        }
    }

    fn logs(line: &str) -> Message {
        Message::LogsReceived(vec![line.into()])
    }

    #[test]
    fn known_container_does_not_refresh() {
        let mut model = Model::new(Parsers::built_in(), vec![container("web-1", "caddy:2")]);
        assert_eq!(update(&mut model, logs(CADDY_LINE)), vec![]);
        assert_eq!(model.lines[0].parsed_message.as_deref(), Some("slow"));
    }

    #[test]
    fn unknown_container_refreshes_once_and_reparses() {
        let mut model = Model::new(Parsers::built_in(), Vec::new());

        assert_eq!(update(&mut model, logs(CADDY_LINE)), vec![LIST]);
        assert_eq!(model.lines[0].parsed_message, None);
        // no second request while the first is running
        assert_eq!(update(&mut model, logs(CADDY_LINE)), vec![]);

        let listed = Message::ContainersListed(vec![container("web-1", "caddy:2")]);
        assert_eq!(update(&mut model, listed), vec![]);
        assert!(matches!(
            model.container_images_state,
            ContainerImageState::ContainerList { .. }
        ));
        assert!(
            model
                .lines
                .iter()
                .all(|l| l.parsed_message.as_deref() == Some("slow"))
        );
        assert!(model.all_levels.contains(&crate::plugins::LogLevel::Warn));
    }

    #[test]
    fn container_missing_from_ps_is_not_refreshed_again() {
        let mut model = Model::new(Parsers::built_in(), Vec::new());
        assert_eq!(update(&mut model, logs(CADDY_LINE)), vec![LIST]);
        assert_eq!(update(&mut model, Message::ContainersListed(vec![])), vec![]);
        assert_eq!(update(&mut model, logs(CADDY_LINE)), vec![]);
    }

    #[test]
    fn container_seen_during_refresh_gets_another_one() {
        let mut model = Model::new(Parsers::built_in(), Vec::new());
        assert_eq!(update(&mut model, logs(CADDY_LINE)), vec![LIST]);
        assert_eq!(
            update(&mut model, logs(&CADDY_LINE.replace("web-1", "web-2"))),
            vec![]
        );

        let listed = Message::ContainersListed(vec![container("web-1", "caddy:2")]);
        assert_eq!(update(&mut model, listed), vec![LIST]);
    }

    #[test]
    fn follow_up_message_is_handled_in_the_same_call() {
        let mut model = Model {
            scroll_back: 5,
            ..Model::new(Parsers::built_in(), Vec::new())
        };
        update(&mut model, Message::OpenSearch);
        let key = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE);
        // key -> SearchEdit -> Follow, with no message sent back through the channel
        assert_eq!(update(&mut model, Message::KeyPressed(key)), vec![]);
        assert_eq!(model.search.as_ref().unwrap().text(), "x");
        assert_eq!(model.scroll_back, 0);
    }
}
