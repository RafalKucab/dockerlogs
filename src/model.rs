use std::collections::{BTreeSet, HashSet};

use crate::{fuzzy::fuzzy_match, input::TextInput, log_line::LogLine, plugins::LogLevel};

pub const MAX_LINES: usize = 10000;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RunningState {
    #[default]
    Running,
    Done,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisplayMode {
    ContainerFilter { cursor: usize },
    LogLevelFilter { cursor: usize },
}

// application state, changed only by `update::update`.
#[derive(Debug)]
pub struct Model {
    pub running_state: RunningState,
    pub lines: Vec<LogLine>,
    /// lines scrolled up from the bottom, counted in the filtered view. 0 = follow tail.
    pub scroll_back: usize,
    pub all_containers: BTreeSet<String>,
    pub filtered_containers: HashSet<String>,
    pub all_levels: BTreeSet<LogLevel>,
    pub filtered_levels: HashSet<LogLevel>,
    pub raw_log: bool,
    pub display_popup: Option<DisplayMode>,
    pub search: Option<TextInput>,
}

impl Default for Model {
    fn default() -> Self {
        Self {
            running_state: RunningState::Running,
            lines: Vec::new(),
            scroll_back: 0,
            all_containers: BTreeSet::new(),
            filtered_containers: HashSet::new(),
            all_levels: BTreeSet::new(),
            filtered_levels: HashSet::new(),
            raw_log: true,
            display_popup: None,
            search: None,
        }
    }
}

impl Model {
    pub fn matches(&self, line: &LogLine) -> bool {
        let container_ok =
            self.filtered_containers.is_empty() || self.filtered_containers.contains(&line.container);
        let level_ok =
            self.filtered_levels.is_empty() || line.level.is_some_and(|l| self.filtered_levels.contains(&l));

        let search_ok = self
            .search
            .as_ref()
            .is_none_or(|s| fuzzy_match(s.text(), &line.message).is_some());

        container_ok && level_ok && search_ok
    }

    pub fn visible_lines(&self) -> Vec<&LogLine> {
        self.lines.iter().filter(|l| self.matches(l)).collect()
    }

    pub fn visible_count(&self) -> usize {
        self.lines.iter().filter(|l| self.matches(l)).count()
    }
}
