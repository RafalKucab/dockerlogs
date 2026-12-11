use crate::{
    fuzzy::fuzzy_match,
    model::{DisplayMode, Model},
    plugins::LogLevel,
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Cell, Clear, List, ListItem, ListState, Padding, Paragraph, Row, Table},
};

const TIMESTAMP_WIDTH: u16 = 23;
const LEVEL_WIDTH: u16 = 5;
const COLUMN_GAPS: u16 = 3;

pub fn view(model: &Model, frame: &mut Frame) {
    let search_height = if model.search.is_some() { 3 } else { 0 };
    let [logs_area, search_area, help_area] = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(search_height),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    frame.render_widget(build_log_panel(model, logs_area), logs_area);

    draw_search_box(frame, model, search_area);

    let shortcuts = build_shortcuts_line(model);
    let [status_area, shortcuts_area] =
        Layout::horizontal([Constraint::Fill(1), Constraint::Length(shortcuts.width() as u16)])
            .areas(help_area);
    frame.render_widget(Paragraph::new(build_status_line(model)), status_area);
    frame.render_widget(Paragraph::new(shortcuts).right_aligned(), shortcuts_area);

    draw_popup(frame, model);
}

fn draw_search_box(frame: &mut Frame, model: &Model, area: Rect) {
    if let Some(search) = &model.search {
        let block = Block::bordered()
            .title(format!(" search [{} matches] ", model.visible_count()))
            .border_style(Style::default().fg(Color::LightCyan));
        let inner = block.inner(area);
        let width = inner.width as usize;

        let offset = (search.cursor() + 1).saturating_sub(width);
        let shown: String = search.text().chars().skip(offset).take(width).collect();

        frame.render_widget(Paragraph::new(shown).block(block), area);
        frame.set_cursor_position((inner.x + (search.cursor() - offset) as u16, inner.y));
    }
}

fn draw_popup(frame: &mut Frame, model: &Model) {
    match model.display_popup {
        Some(DisplayMode::ContainerFilter { cursor }) => {
            let containers = model
                .all_containers
                .iter()
                .map(|c| (c.clone(), model.filtered_containers.contains(c)))
                .collect();
            draw_popup_with_selections(
                frame,
                "filter containers",
                "no containers yet",
                containers,
                cursor,
            );
        }
        Some(DisplayMode::LogLevelFilter { cursor }) => {
            let levels = model
                .all_levels
                .iter()
                .map(|l| (l.as_str().to_string(), model.filtered_levels.contains(l)))
                .collect();
            draw_popup_with_selections(
                frame,
                "filter log levels",
                "no log levels detected yet",
                levels,
                cursor,
            );
        }
        None => {}
    }
}

fn draw_popup_with_selections(
    frame: &mut Frame,
    title: &str,
    empty: &str,
    entries: Vec<(String, bool)>,
    cursor: usize,
) {
    // border (1) + margin (1) on each side
    const FRAME: usize = 4;
    // "[x] " before every label
    const MARK: usize = 4;

    let width = entries
        .iter()
        .map(|(label, _)| label.chars().count() + MARK + FRAME + 2)
        .max()
        .unwrap_or(0)
        .max(30) as u16;
    let height = (entries.len().max(1) + FRAME) as u16;
    let area = frame
        .area()
        .centered(Constraint::Length(width), Constraint::Length(height));
    // pad title so it doesn't touch the border corners; 1 char margin around the content
    let block = Block::bordered()
        .title(format!(" {title} "))
        .padding(Padding::uniform(1));

    frame.render_widget(Clear, area);

    if entries.is_empty() {
        frame.render_widget(Paragraph::new(empty).block(block), area);
        return;
    }

    let items: Vec<ListItem> = entries
        .into_iter()
        .map(|(label, selected)| {
            let mark = if selected { "[x]" } else { "[ ]" };
            ListItem::new(format!("{mark} {label}"))
        })
        .collect();
    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().fg(Color::Black).bg(Color::Cyan));
    let mut state = ListState::default().with_selected(Some(cursor));

    frame.render_stateful_widget(list, area, &mut state);
}

fn level_color(level: LogLevel) -> Color {
    match level {
        LogLevel::Trace => Color::DarkGray,
        LogLevel::Debug => Color::Blue,
        LogLevel::Info => Color::Green,
        LogLevel::Warn => Color::Yellow,
        LogLevel::Error => Color::Red,
        LogLevel::Fatal => Color::Magenta,
    }
}

fn build_status_line(model: &Model) -> Line<'static> {
    let mut status = String::from("[mode: ");
    if model.scroll_back == 0 {
        status += "follow] ";
    } else {
        status += "paused] "
    }
    if !model.filtered_containers.is_empty() {
        let mut names: Vec<&str> = model.filtered_containers.iter().map(String::as_str).collect();
        names.sort();
        status += &format!("[containers: {}] ", names.join(", "));
    }
    if !model.filtered_levels.is_empty() {
        let mut levels: Vec<LogLevel> = model.filtered_levels.iter().copied().collect();
        levels.sort();
        let names: Vec<&str> = levels.into_iter().map(LogLevel::as_str).collect();
        status += &format!("[levels: {}] ", names.join(", "));
    }
    status += "[log: ";
    status += if model.raw_log { "raw line]" } else { "parsed]" };
    if model.wrap_lines {
        status += " [wrap]";
    }
    Line::styled(status, Style::default().fg(Color::Yellow))
}

fn build_log_panel(model: &Model, area: Rect) -> Table<'_> {
    let block = Block::bordered().title(" docker-compose logs ");
    let inner = block.inner(area);
    let inner_height = (inner.height as usize).saturating_sub(1);
    let lines = model.visible_lines();
    let end = lines.len().saturating_sub(model.scroll_back);
    // at most one row per line, so the newest `inner_height` lines are all that can be shown
    let candidates = &lines[end.saturating_sub(inner_height)..end];
    let container_width = candidates
        .iter()
        .map(|l| l.container.chars().count())
        .max()
        .unwrap_or(0)
        .clamp("CONTAINER".len(), 30) as u16;
    let log_width = inner
        .width
        .saturating_sub(container_width + TIMESTAMP_WIDTH + LEVEL_WIDTH + COLUMN_GAPS)
        as usize;

    // each line's message split into the rows it takes
    let wrapped: Vec<Vec<(usize, usize)>> = candidates
        .iter()
        .map(|line| {
            let text = line.display_message(model.raw_log);
            if model.wrap_lines {
                wrap_ranges(text, log_width)
            } else {
                vec![(0, text.chars().count())]
            }
        })
        .collect();
    // newest lines first, as many as fit; the newest one is shown even when it is too tall
    let mut height = 0;
    let shown = wrapped
        .iter()
        .rev()
        .take_while(|ranges| {
            height += ranges.len();
            height <= inner_height
        })
        .count()
        .max(1)
        .min(candidates.len());
    let first = candidates.len() - shown;
    let visible = candidates[first..].iter().zip(wrapped[first..].iter());

    let header = Row::new(["CONTAINER", "TIMESTAMP", "LEVEL", "LOG"])
        .style(Style::default().add_modifier(Modifier::BOLD));
    let query = model
        .search
        .as_ref()
        .map(|s| s.text())
        .filter(|q| !q.trim().is_empty());
    let rows = visible.map(|(line, ranges)| {
        let text = line.display_message(model.raw_log);
        // the search runs on the raw message, so highlight only when the raw message is shown
        let positions = match query {
            Some(q) if text == line.message => fuzzy_match(q, text).unwrap_or_default(),
            _ => Vec::new(),
        };
        let byte_at: Vec<usize> = text.char_indices().map(|(b, _)| b).chain([text.len()]).collect();
        let message: Vec<Line> = ranges
            .iter()
            .map(|&(start, end)| {
                let part = &text[byte_at[start]..byte_at[end]];
                let part_positions: Vec<usize> = positions
                    .iter()
                    .filter(|&&p| p >= start && p < end)
                    .map(|p| p - start)
                    .collect();
                highlight(part, &part_positions)
            })
            .collect();
        Row::new([
            Cell::from(Span::styled(
                line.container.as_str(),
                Style::default().fg(Color::Cyan),
            )),
            Cell::from(Span::styled(
                line.timestamp.as_str(),
                Style::default().fg(Color::DarkGray),
            )),
            Cell::from(match line.level {
                Some(level) => Span::styled(level.as_str(), Style::default().fg(level_color(level))),
                None => Span::raw(""),
            }),
            Cell::from(message),
        ])
        .height(ranges.len() as u16)
    });

    Table::new(
        rows,
        [
            Constraint::Length(container_width),
            Constraint::Length(TIMESTAMP_WIDTH),
            Constraint::Length(LEVEL_WIDTH),
            Constraint::Fill(1),
        ],
    )
    .header(header)
    .block(block)
}

// splits `text` into rows at most `width` chars wide, as char index ranges
// rows break at the last space that fits
fn wrap_ranges(text: &str, width: usize) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut ranges = Vec::new();
    let mut start = 0;
    while width > 0 && chars.len() - start > width {
        let limit = start + width;
        match (start + 1..=limit).rev().find(|&i| chars[i] == ' ') {
            Some(space) => {
                ranges.push((start, space));
                start = space + 1;
            }
            None => {
                ranges.push((start, limit));
                start = limit;
            }
        }
    }
    ranges.push((start, chars.len()));
    ranges
}

fn highlight<'a>(text: &'a str, positions: &[usize]) -> Line<'a> {
    let match_style = Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD);
    let span = |s: &'a str, matched: bool| {
        if matched {
            Span::styled(s, match_style)
        } else {
            Span::raw(s)
        }
    };

    let mut spans = Vec::new();
    let mut positions = positions.iter().copied().peekable();
    let mut start = 0;
    let mut in_match = false;
    for (ci, (bi, _)) in text.char_indices().enumerate() {
        let matched = positions.next_if_eq(&ci).is_some();
        if matched != in_match {
            if bi > start {
                spans.push(span(&text[start..bi], in_match));
            }
            start = bi;
            in_match = matched;
        }
    }
    if start < text.len() {
        spans.push(span(&text[start..], in_match));
    }
    Line::from(spans)
}

fn build_shortcuts_line(model: &Model) -> Line<'static> {
    let key_style = Style::default().fg(Color::LightCyan).add_modifier(Modifier::BOLD);
    let separator = Style::default().fg(Color::DarkGray);
    let shortcuts: &[(&str, &str)] = if model.search.is_some() {
        &[("←/→", "move"), ("home/end", "start/end"), ("esc", "close")]
    } else if model.display_popup.is_some() {
        &[
            ("↑/k", "up"),
            ("↓/j", "down"),
            ("space", "toggle"),
            ("enter/esc", "close"),
        ]
    } else {
        &[
            ("q", "quit"),
            ("↑/k", "up"),
            ("↓/j", "down"),
            ("PgUp/PgDn/CTRL+u/CTRL+d", "page"),
            ("g", "top"),
            ("G", "follow"),
            ("c", "containers"),
            ("l", "levels"),
            ("t", "toogle raw/msg"),
            ("w", "wrap"),
            ("/", "search"),
        ]
    };
    let mut spans = Vec::new();

    for (i, (key, desc)) in shortcuts.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" | ", separator));
        }
        spans.push(Span::styled(format!("[{key}]"), key_style));
        spans.push(Span::raw(format!(" {desc}")));
    }
    spans.push(Span::raw(" "));

    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrap(text: &str, width: usize) -> Vec<&str> {
        let byte_at: Vec<usize> = text.char_indices().map(|(b, _)| b).chain([text.len()]).collect();
        wrap_ranges(text, width)
            .into_iter()
            .map(|(start, end)| &text[byte_at[start]..byte_at[end]])
            .collect()
    }

    #[test]
    fn short_text_is_one_row() {
        assert_eq!(wrap("short", 10), ["short"]);
        assert_eq!(wrap("exactly10!", 10), ["exactly10!"]);
        assert_eq!(wrap("", 10), [""]);
    }

    #[test]
    fn breaks_at_the_last_space_that_fits() {
        assert_eq!(wrap("the quick brown fox", 10), ["the quick", "brown fox"]);
        assert_eq!(wrap("aaaa bbbb cccc", 9), ["aaaa bbbb", "cccc"]);
    }

    #[test]
    fn cuts_words_longer_than_the_width() {
        assert_eq!(wrap("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap("ab cdefghij", 4), ["ab", "cdef", "ghij"]);
    }

    #[test]
    fn counts_chars_not_bytes() {
        assert_eq!(wrap("zażółć gęślą", 6), ["zażółć", "gęślą"]);
    }

    #[test]
    fn zero_width_keeps_one_row() {
        assert_eq!(wrap("no room", 0), ["no room"]);
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use crate::{message::Message, plugins::Parsers, update::update};
    use ratatui::{Terminal, backend::TestBackend};

    fn render(model: &Model, width: u16, height: u16) -> Vec<String> {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| view(model, frame)).unwrap();
        let buffer = terminal.backend().buffer();
        (0..height)
            .map(|y| (0..width).map(|x| buffer[(x, y)].symbol()).collect::<String>())
            .collect()
    }

    fn model_with(lines: &[&str]) -> Model {
        let mut model = Model::new(Parsers::built_in(), Vec::new());
        let raw = lines.iter().map(|l| format!("web-1 | {l}")).collect();
        update(&mut model, Message::LogsReceived(raw));
        model
    }

    // the LOG column starts after the container (9), timestamp (23) and level (5) columns
    fn log_column(screen: &[String]) -> Vec<String> {
        screen
            .iter()
            .map(|row| row.chars().skip(1 + 9 + 1 + 23 + 1 + 5 + 1).collect::<String>())
            .map(|s| s.trim_end_matches(['│', ' ']).to_string())
            .collect()
    }

    #[test]
    fn wraps_long_lines_and_fills_from_the_bottom() {
        let mut model = model_with(&["first", "one two three four five six seven"]);
        // 2 + 9 + 23 + 5 + 3 = 42 columns before LOG, 12 left for it
        update(&mut model, Message::ToggleWrap);
        // border, header, 5 log rows, border, status bar
        let screen = log_column(&render(&model, 54, 9));
        assert_eq!(
            &screen[1..7],
            ["LOG", "first", "one two", "three four", "five six", "seven"]
        );

        update(&mut model, Message::ToggleWrap);
        let screen = log_column(&render(&model, 54, 9));
        assert_eq!(&screen[2..4], ["first", "one two thre"]);
    }

    #[test]
    fn drops_older_lines_that_no_longer_fit() {
        let mut model = model_with(&["old", "a b c d e"]);
        update(&mut model, Message::ToggleWrap);
        // 3 rows for logs, the last line alone takes them: "a b", "c d", "e" with LOG 3 wide
        let screen = log_column(&render(&model, 45, 7));
        assert_eq!(&screen[2..5], ["a b", "c d", "e"]);
    }
}
