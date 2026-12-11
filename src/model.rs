use std::collections::{BTreeSet, HashMap, HashSet};

use crate::{
    docker::Container,
    fuzzy::fuzzy_match,
    input::TextInput,
    log_line::LogLine,
    plugins::{LogLevel, Parsers},
};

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

#[derive(Debug)]
pub enum ContainerImageState {
    ContainerList {
        container_images: HashMap<String, String>,
        unresolved_containers: HashSet<String>,
    },
    Refreshing {
        container_images: HashMap<String, String>,
        unresolved_containers: HashSet<String>,
        requested_for: HashSet<String>,
    },
}

impl ContainerImageState {
    pub fn new(containers: Vec<Container>) -> Self {
        Self::ContainerList {
            container_images: containers.into_iter().map(|c| (c.name, c.image)).collect(),
            unresolved_containers: HashSet::new(),
        }
    }

    pub fn images(&self) -> &HashMap<String, String> {
        match self {
            Self::ContainerList { container_images, .. } | Self::Refreshing { container_images, .. } => {
                container_images
            }
        }
    }

    pub fn image_of(&self, container: &str) -> Option<&str> {
        self.images().get(container).map(String::as_str)
    }

    pub fn start_refresh<'a>(&mut self, seen: impl IntoIterator<Item = &'a String>) -> bool {
        let Self::ContainerList {
            container_images,
            unresolved_containers,
        } = self
        else {
            return false;
        };
        let requested_for: HashSet<String> = seen
            .into_iter()
            .filter(|name| !container_images.contains_key(*name) && !unresolved_containers.contains(*name))
            .cloned()
            .collect();
        if requested_for.is_empty() {
            return false;
        }
        *self = Self::Refreshing {
            container_images: std::mem::take(container_images),
            unresolved_containers: std::mem::take(unresolved_containers),
            requested_for,
        };
        true
    }

    // applies the result of a refresh. returns the containers whose image changed.
    pub fn finish_refresh(&mut self, containers: Vec<Container>) -> HashSet<String> {
        let (mut container_images, mut unresolved_containers, requested_for) =
            match std::mem::replace(self, Self::new(Vec::new())) {
                Self::ContainerList {
                    container_images,
                    unresolved_containers,
                } => (container_images, unresolved_containers, HashSet::new()),
                Self::Refreshing {
                    container_images,
                    unresolved_containers,
                    requested_for,
                } => (container_images, unresolved_containers, requested_for),
            };

        let mut changed = HashSet::new();
        for container in containers {
            if container_images.get(&container.name) != Some(&container.image) {
                changed.insert(container.name.clone());
                container_images.insert(container.name, container.image);
            }
        }
        // only the containers this refresh was asked about; ones seen meanwhile get their own
        unresolved_containers.extend(
            requested_for
                .into_iter()
                .filter(|name| !container_images.contains_key(name)),
        );

        *self = Self::ContainerList {
            container_images,
            unresolved_containers,
        };
        changed
    }
}

// application state, changed only by `update::update`.
#[derive(Debug)]
pub struct Model {
    pub running_state: RunningState,
    pub lines: Vec<LogLine>,
    pub scroll_back: usize,
    pub all_containers: BTreeSet<String>,
    pub filtered_containers: HashSet<String>,
    pub all_levels: BTreeSet<LogLevel>,
    pub filtered_levels: HashSet<LogLevel>,
    pub raw_log: bool,
    pub wrap_lines: bool,
    pub display_popup: Option<DisplayMode>,
    pub search: Option<TextInput>,
    pub parsers: Parsers,
    pub container_images_state: ContainerImageState,
}

impl Model {
    pub fn new(parsers: Parsers, containers: Vec<Container>) -> Self {
        Self {
            running_state: RunningState::Running,
            lines: Vec::new(),
            // lines scrolled up from the bottom, counted in the filtered view. 0 = follow tail.
            scroll_back: 0,
            all_containers: BTreeSet::new(),
            filtered_containers: HashSet::new(),
            all_levels: BTreeSet::new(),
            filtered_levels: HashSet::new(),
            raw_log: true,
            wrap_lines: false,
            display_popup: None,
            search: None,
            parsers,
            container_images_state: ContainerImageState::new(containers),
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
