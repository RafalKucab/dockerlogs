use crate::docker::Container;
use ratatui::crossterm::event::KeyEvent;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Quit,
    LogsReceived(Vec<String>),
    ContainersListed(Vec<Container>),
    HttpResponded,
    KeyPressed(KeyEvent),
    Resize,

    // log panel
    ScrollUp(usize),
    ScrollDown(usize),
    ScrollTop,
    Follow,
    ToggleRawLog,
    ToggleWrap,

    // popups
    OpenContainerPopup,
    OpenLogLevelPopup,
    ClosePopup,
    PopupCursorUp,
    PopupCursorDown,
    PopupToggle,

    // search input
    OpenSearch,
    CloseSearch,
    SearchEdit(SearchEdit),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchEdit {
    Insert(char),
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
}
