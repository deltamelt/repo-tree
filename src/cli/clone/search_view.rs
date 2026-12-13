//! Search view of `rt clone`: search the forge for the repository to clone.
//!
//! The query is typed, then sent to the forge on Enter. The progress of the
//! request is shown until its results replace the previous ones, among which
//! the repository to clone is selected.
use std::collections::HashSet;
use std::error::Error;
use std::io::IsTerminal;
use std::io::Stderr;
use std::pin::Pin;
use std::time::Duration;
use std::time::Instant;

use crossterm::event;
use crossterm::event::Event;
use crossterm::event::KeyCode;
use crossterm::event::KeyEvent;
use crossterm::event::KeyEventKind;
use crossterm::event::KeyModifiers;
use crossterm::execute;
use crossterm::terminal;
use crossterm::terminal::EnterAlternateScreen;
use crossterm::terminal::LeaveAlternateScreen;
use ratatui::Frame;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Constraint;
use ratatui::layout::Layout;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::style::Modifier;
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::text::Span;
use ratatui::widgets::Block;
use ratatui::widgets::List;
use ratatui::widgets::ListItem;
use ratatui::widgets::ListState;
use ratatui::widgets::Paragraph;
use ratatui::widgets::Wrap;

use crate::config::Config;
use crate::forge::ForgeRepository;
use crate::forge::Forges;
use crate::ui::Ui;

/// Interval at which the progress of a search is redrawn, and the keys read.
const TICK: Duration = Duration::from_millis(80);

/// Frames of the spinner showing a search in progress.
const SPINNER: [char; 10] = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];

/// A host which forge can be searched, with the hint on the queries of the
/// forge.
pub type SearchHost = (String, &'static str);

/// A repository found on the forge.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The repository, as the forge describes it.
    pub repository: ForgeRepository,
    /// Whether the repository is in the repo tree already.
    pub cloned: bool,
}

/// Part of the view receiving the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Focus {
    /// The query is edited.
    Query,
    /// A result is selected.
    Results,
}

/// What the view asks for after a key.
#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    /// Nothing more than drawing the view again.
    None,
    /// Search the forge of the host for the query, stopping the search in
    /// progress if any.
    Search {
        /// Host of the forge to search.
        host: String,
        /// Query, in the syntax of the forge.
        query: String,
    },
    /// Stop the search in progress.
    Cancel,
    /// Clone the repository of the host.
    Select {
        /// Host of the forge of the repository.
        host: String,
        /// The repository.
        repository: ForgeRepository,
    },
    /// Leave without selecting anything.
    Quit,
}

/// Outcome of the last search, shown in the status line.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Status {
    /// No search done yet.
    Waiting,
    /// A search is in progress since the instant.
    Searching(Instant),
    /// The search found the results.
    Found,
    /// The search was stopped.
    Canceled,
    /// The search failed with the error.
    Failed(String),
}

/// State of the search view.
pub struct SearchView {
    /// Hosts which forge can be searched, with the hint on the queries of
    /// their forge.
    hosts: Vec<SearchHost>,
    /// Index in `hosts` of the host searched.
    host: usize,
    /// Query being typed.
    query: String,
    /// Position of the cursor in the query, in characters.
    cursor: usize,
    /// Part of the view receiving the keys.
    focus: Focus,
    /// Query of the search in progress or of the results shown.
    searched: Option<String>,
    /// Results of the last search.
    results: Vec<Found>,
    /// Selected result.
    selected: ListState,
    /// Outcome of the last search.
    status: Status,
}

impl SearchView {
    /// Build the view searching the forge of `hosts[host]` (`hosts` is not
    /// empty) starting with `query`.
    pub fn new(hosts: Vec<SearchHost>, host: usize, query: &str) -> Self {
        Self {
            hosts,
            host,
            query: query.to_string(),
            cursor: query.chars().count(),
            focus: Focus::Query,
            searched: None,
            results: Vec::new(),
            selected: ListState::default(),
            status: Status::Waiting,
        }
    }

    /// Host of the forge searched.
    fn host(&self) -> &str {
        &self.hosts[self.host].0
    }

    /// Ask for the search of the query typed, and show its progress.
    pub fn search(&mut self) -> Action {
        self.status = Status::Searching(Instant::now());
        self.searched = Some(self.query.clone());

        Action::Search {
            host: self.host().to_string(),
            query: self.query.clone(),
        }
    }

    /// Whether a search is in progress.
    fn is_searching(&self) -> bool {
        matches!(self.status, Status::Searching(_))
    }

    /// Show the outcome of the search in progress.
    pub fn searched(&mut self, result: Result<Vec<Found>, Box<dyn Error>>) {
        match result {
            Ok(results) => {
                self.status = Status::Found;
                self.selected.select((!results.is_empty()).then_some(0));
                if !results.is_empty() {
                    self.focus = Focus::Results;
                }
                self.results = results;
            }
            Err(err) => {
                self.status = Status::Failed(err.to_string());
                self.results.clear();
                self.selected.select(None);
                self.focus = Focus::Query;
            }
        }
    }

    /// Byte offset in the query of the character at `index`.
    fn byte_offset(&self, index: usize) -> usize {
        self.query
            .char_indices()
            .nth(index)
            .map_or(self.query.len(), |(offset, _)| offset)
    }

    /// Edit the query with `key`. Whether the key edits the query.
    fn edit_query(&mut self, key: KeyEvent) -> bool {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        let length = self.query.chars().count();

        match key.code {
            KeyCode::Char('a') if control => self.cursor = 0,
            KeyCode::Char('e') if control => self.cursor = length,
            KeyCode::Char('u') if control => {
                self.query
                    .replace_range(..self.byte_offset(self.cursor), "");
                self.cursor = 0;
            }
            KeyCode::Char(c) if !control => {
                let offset = self.byte_offset(self.cursor);
                self.query.insert(offset, c);
                self.cursor += 1;
            }
            KeyCode::Backspace if self.cursor > 0 => {
                self.cursor -= 1;
                self.query.remove(self.byte_offset(self.cursor));
            }
            KeyCode::Delete if self.cursor < length => {
                self.query.remove(self.byte_offset(self.cursor));
            }
            KeyCode::Left => self.cursor = self.cursor.saturating_sub(1),
            KeyCode::Right => self.cursor = (self.cursor + 1).min(length),
            KeyCode::Home => self.cursor = 0,
            KeyCode::End => self.cursor = length,
            _ => return false,
        }

        true
    }

    /// Move the selection among the results by `offset`, going back to the
    /// query above the first result.
    fn move_selection(&mut self, offset: isize) {
        let Some(selected) = self.selected.selected() else {
            return;
        };
        let last = self.results.len().saturating_sub(1);

        match selected.checked_add_signed(offset) {
            Some(index) => self.selected.select(Some(index.min(last))),
            None if selected == 0 => self.focus = Focus::Query,
            None => self.selected.select(Some(0)),
        }
    }

    /// Search the next forge: the results of the previous one are left.
    fn next_host(&mut self) -> Action {
        if self.hosts.len() < 2 {
            return Action::None;
        }

        let cancel = self.is_searching();
        self.host = (self.host + 1) % self.hosts.len();
        self.results.clear();
        self.selected.select(None);
        self.searched = None;
        self.focus = Focus::Query;
        self.status = Status::Waiting;

        if cancel { Action::Cancel } else { Action::None }
    }

    /// Handle the key `key`.
    pub fn on_key(&mut self, key: KeyEvent) -> Action {
        if key.kind == KeyEventKind::Release {
            return Action::None;
        }

        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if control => return Action::Quit,
            KeyCode::Esc if self.is_searching() => {
                self.status = Status::Canceled;
                return Action::Cancel;
            }
            KeyCode::Esc => return Action::Quit,
            KeyCode::Tab => return self.next_host(),
            _ => {}
        }

        match self.focus {
            Focus::Query => match key.code {
                KeyCode::Enter => return self.search(),
                KeyCode::Down if self.selected.selected().is_some() => {
                    self.focus = Focus::Results;
                }
                _ => {
                    self.edit_query(key);
                }
            },
            Focus::Results => match key.code {
                KeyCode::Enter => {
                    if let Some(found) = self
                        .selected
                        .selected()
                        .and_then(|index| self.results.get(index))
                    {
                        return Action::Select {
                            host: self.host().to_string(),
                            repository: found.repository.clone(),
                        };
                    }
                }
                KeyCode::Up => self.move_selection(-1),
                KeyCode::Down => self.move_selection(1),
                KeyCode::PageUp => self.move_selection(-10),
                KeyCode::PageDown => self.move_selection(10),
                // Typing goes back to the query.
                _ => {
                    if self.edit_query(key) {
                        self.focus = Focus::Query;
                    }
                }
            },
        }

        Action::None
    }

    /// Line of the query, with the forge searched.
    fn render_query(&self, frame: &mut Frame<'_>, area: Rect) {
        let mut title = format!(" Search {} ", self.host());
        if self.hosts.len() > 1 {
            title.push_str("(Tab: next forge) ");
        }
        let block = Block::bordered().title(title).border_style(
            if self.focus == Focus::Query {
                Style::new().fg(Color::Cyan)
            } else {
                Style::new()
            },
        );
        let inner = block.inner(area);

        let hint = Span::styled(
            self.hosts[self.host].1,
            Style::new().add_modifier(Modifier::DIM),
        );
        let line = if self.query.is_empty() {
            Line::from(hint)
        } else {
            Line::from(self.query.as_str())
        };
        frame.render_widget(Paragraph::new(line).block(block), area);

        if self.focus == Focus::Query {
            let cursor = u16::try_from(self.cursor).unwrap_or(u16::MAX);
            frame.set_cursor_position((
                inner.x.saturating_add(cursor).min(inner.right()),
                inner.y,
            ));
        }
    }

    /// List of the results.
    fn render_results(&mut self, frame: &mut Frame<'_>, area: Rect) {
        let items: Vec<ListItem<'_>> = self
            .results
            .iter()
            .map(|found| {
                let mut spans =
                    vec![Span::from(found.repository.full_name.as_str())];
                if found.cloned {
                    spans.push(Span::styled(
                        " [cloned]",
                        Style::new().fg(Color::Green),
                    ));
                }
                if found.repository.archived {
                    spans.push(Span::styled(
                        " [archived]",
                        Style::new().fg(Color::Yellow),
                    ));
                }
                if found.repository.fork {
                    spans.push(Span::styled(
                        " [fork]",
                        Style::new().fg(Color::Magenta),
                    ));
                }
                if let Some(description) = &found.repository.description {
                    spans.push(Span::styled(
                        format!("  {}", description.replace('\n', " ")),
                        Style::new().add_modifier(Modifier::DIM),
                    ));
                }
                ListItem::new(Line::from(spans))
            })
            .collect();

        let title = match &self.searched {
            Some(query) if query.is_empty() => " Your repositories ".into(),
            Some(query) => format!(" Results for \"{query}\" "),
            None => " Results ".into(),
        };
        let list = List::new(items)
            .block(Block::bordered().title(title).border_style(
                if self.focus == Focus::Results {
                    Style::new().fg(Color::Cyan)
                } else {
                    Style::new()
                },
            ))
            .highlight_style(Style::new().add_modifier(Modifier::REVERSED))
            .highlight_symbol("> ");

        frame.render_stateful_widget(list, area, &mut self.selected);
    }

    /// Details of the selected result.
    fn render_details(&self, frame: &mut Frame<'_>, area: Rect) {
        let block = Block::bordered().title(" Details ");
        let Some(found) = self
            .selected
            .selected()
            .and_then(|index| self.results.get(index))
        else {
            frame.render_widget(block, area);
            return;
        };
        let repository = &found.repository;

        let mut lines = vec![Line::styled(
            repository.full_name.as_str(),
            Style::new().add_modifier(Modifier::BOLD),
        )];
        if found.cloned {
            lines.push(Line::styled(
                "Already cloned",
                Style::new().fg(Color::Green),
            ));
        }
        if repository.archived {
            lines
                .push(Line::styled("Archived", Style::new().fg(Color::Yellow)));
        }
        if repository.fork {
            lines.push(Line::styled(
                "Fork, its parent added as a remote when cloned",
                Style::new().fg(Color::Magenta),
            ));
        }
        lines.push(Line::default());
        lines.push(Line::from(
            repository
                .description
                .as_deref()
                .unwrap_or("No description"),
        ));

        frame.render_widget(
            Paragraph::new(lines)
                .block(block)
                .wrap(Wrap { trim: false }),
            area,
        );
    }

    /// Status line: the progress or outcome of the search, and the keys.
    fn render_status(&self, frame: &mut Frame<'_>, area: Rect) {
        let host = self.host();
        let (status, style) = match &self.status {
            Status::Waiting => (
                "Type the query, then Enter to search".to_string(),
                Style::new(),
            ),
            Status::Searching(start) => {
                let elapsed = start.elapsed();
                let frame_index =
                    usize::try_from(elapsed.as_millis() / TICK.as_millis())
                        .unwrap_or_default();
                (
                    format!(
                        "{} Searching {host}... {:.1}s",
                        SPINNER[frame_index % SPINNER.len()],
                        elapsed.as_secs_f32()
                    ),
                    Style::new().fg(Color::Cyan),
                )
            }
            Status::Found => (
                match self.results.len() {
                    0 => "No repository found".to_string(),
                    1 => "1 repository".to_string(),
                    count => format!("{count} repositories"),
                },
                Style::new(),
            ),
            Status::Canceled => ("Search canceled".to_string(), Style::new()),
            Status::Failed(err) => {
                (format!("Error: {err}"), Style::new().fg(Color::Red))
            }
        };
        let keys = match (self.focus, self.is_searching()) {
            (_, true) => "Esc: cancel",
            (Focus::Query, false) => "Enter: search  Esc: quit",
            (Focus::Results, false) => "Enter: clone  ↑↓: select  Esc: quit",
        };

        frame.render_widget(
            Paragraph::new(vec![
                Line::styled(status, style),
                Line::styled(keys, Style::new().add_modifier(Modifier::DIM)),
            ])
            .wrap(Wrap { trim: false }),
            area,
        );
    }

    /// Draw the view.
    pub fn render(&mut self, frame: &mut Frame<'_>) {
        let [query, body, status] = Layout::vertical([
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(2),
        ])
        .areas(frame.area());
        let [results, details] = Layout::horizontal([
            Constraint::Percentage(60),
            Constraint::Percentage(40),
        ])
        .areas(body);

        self.render_query(frame, query);
        self.render_results(frame, results);
        self.render_details(frame, details);
        self.render_status(frame, status);
    }
}

/// The terminal the view is drawn on, in raw mode on the alternate screen of
/// the standard error, restored when dropped.
struct ViewTerminal(Terminal<CrosstermBackend<Stderr>>);

impl ViewTerminal {
    /// Take over the terminal of the standard error, which leaves the
    /// standard output to the result of `rt clone`.
    fn new() -> Result<Self, Box<dyn Error>> {
        ensure_terminal()?;
        terminal::enable_raw_mode()
            .map_err(|err| format!("Unable to set up the terminal: {err}"))?;
        // From now on, dropping restores the terminal.
        let mut stderr = std::io::stderr();
        execute!(stderr, EnterAlternateScreen)
            .and_then(|()| Terminal::new(CrosstermBackend::new(stderr)))
            .map(Self)
            .map_err(|err| {
                restore();
                format!("Unable to set up the terminal: {err}").into()
            })
    }
}

/// Check the view can be drawn: the standard error is a terminal.
pub fn ensure_terminal() -> Result<(), Box<dyn Error>> {
    if std::io::stderr().is_terminal() {
        Ok(())
    } else {
        Err("Searching the forge needs a terminal: give the URL of the \
             repository to clone instead"
            .into())
    }
}

/// Give the terminal back as it was before the view.
fn restore() {
    // Nothing better to do than leaving it as is if it fails.
    let _ = execute!(std::io::stderr(), LeaveAlternateScreen);
    let _ = terminal::disable_raw_mode();
}

impl Drop for ViewTerminal {
    fn drop(&mut self) {
        let _ = self.0.show_cursor();
        restore();
    }
}

/// A search of the forge in progress.
type Pending<'forges> = Pin<
    Box<
        dyn Future<Output = Result<Vec<ForgeRepository>, Box<dyn Error>>>
            + 'forges,
    >,
>;

/// Open the search view of the forges of `hosts`, starting with the one at
/// index `host`, and get the selected repository with the host of its forge.
/// A non-empty `query` is searched at once. `cloned` holds the host and
/// lowercase name of the repositories of the repo tree. `None` when nothing
/// is selected.
pub async fn run(
    ui: &Ui<'_>,
    config: &Config,
    forges: &mut Forges,
    hosts: Vec<SearchHost>,
    host: usize,
    query: &str,
    cloned: &HashSet<(String, String)>,
) -> Result<Option<(String, ForgeRepository)>, Box<dyn Error>> {
    let mut view = SearchView::new(hosts, host, query);
    let mut terminal = ViewTerminal::new()?;
    let mut pending: Option<Pending<'_>> = None;
    let mut action = if query.is_empty() {
        Action::None
    } else {
        view.search()
    };

    loop {
        match action {
            Action::None => {}
            Action::Search { host, query } => {
                // Stop the previous search before starting the next one, as
                // both use the forges: only an assignment ends its borrow.
                #[expect(
                    unused_assignments,
                    reason = "the assignment drops the previous search"
                )]
                {
                    pending = None;
                }
                let forges = &mut *forges;
                pending = Some(Box::pin(async move {
                    forges.search(ui, config, &host, &query).await
                }));
            }
            Action::Cancel => pending = None,
            Action::Select { host, repository } => {
                return Ok(Some((host, repository)));
            }
            Action::Quit => return Ok(None),
        }
        action = Action::None;

        terminal
            .0
            .draw(|frame| view.render(frame))
            .map_err(|err| format!("Unable to draw the search view: {err}"))?;

        let event = if let Some(search) = pending.as_mut() {
            let result = tokio::select! {
                result = search => Some(result),
                () = tokio::time::sleep(TICK) => None,
            };
            if let Some(result) = result {
                pending = None;
                let host = view.host().to_string();
                view.searched(result.map(|repositories| {
                    repositories
                        .into_iter()
                        .map(|repository| Found {
                            cloned: cloned.contains(&(
                                host.clone(),
                                repository.full_name.to_lowercase(),
                            )),
                            repository,
                        })
                        .collect()
                }));
                continue;
            }
            event::poll(Duration::ZERO)
                .and_then(|ready| ready.then(event::read).transpose())
        } else {
            event::read().map(Some)
        }
        .map_err(|err| format!("Unable to read the terminal: {err}"))?;

        if let Some(Event::Key(key)) = event {
            action = view.on_key(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use ratatui::backend::TestBackend;

    use super::*;

    /// Hosts to search named `names`.
    fn hosts(names: &[&str]) -> Vec<SearchHost> {
        names
            .iter()
            .map(|name| ((*name).to_string(), "Hint"))
            .collect()
    }

    /// Press of the key `code`.
    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    /// Type `text` in the view.
    fn type_text(view: &mut SearchView, text: &str) {
        for c in text.chars() {
            assert_eq!(view.on_key(key(KeyCode::Char(c))), Action::None);
        }
    }

    /// A repository found named `name`.
    fn found(name: &str) -> Found {
        Found {
            repository: ForgeRepository {
                full_name: name.to_string(),
                archived: false,
                clone_url: None,
                ssh_url: None,
                description: Some(format!("About {name}")),
                fork: false,
                parent: None,
            },
            cloned: false,
        }
    }

    /// Draw the view on a terminal of 80 columns and 12 lines.
    fn screen(view: &mut SearchView) -> String {
        let mut terminal =
            Terminal::new(TestBackend::new(80, 12)).expect("test terminal");
        terminal.draw(|frame| view.render(frame)).expect("drawn");
        let buffer = terminal.backend().buffer();

        buffer
            .content()
            .chunks(usize::from(buffer.area.width))
            .map(|line| {
                line.iter().map(ratatui::buffer::Cell::symbol).collect()
            })
            .collect::<Vec<String>>()
            .join("\n")
    }

    #[test]
    fn typing_does_not_search_until_enter() {
        let mut view = SearchView::new(hosts(&["github.com"]), 0, "");

        type_text(&mut view, "tree");
        assert!(!view.is_searching());

        assert_eq!(
            view.on_key(key(KeyCode::Enter)),
            Action::Search {
                host: "github.com".into(),
                query: "tree".into()
            }
        );
        assert!(view.is_searching());
        assert!(screen(&mut view).contains("Searching github.com..."));
    }

    #[test]
    fn query_editing() {
        let mut view = SearchView::new(hosts(&["github.com"]), 0, "rpo");

        view.on_key(key(KeyCode::Left));
        view.on_key(key(KeyCode::Left));
        type_text(&mut view, "e");
        view.on_key(key(KeyCode::End));
        view.on_key(key(KeyCode::Backspace));
        type_text(&mut view, "o-é");

        assert_eq!(view.query, "repo-é");
        view.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
        assert_eq!(view.query, "");
    }

    #[test]
    fn results_are_selected_and_cloned() {
        let mut view = SearchView::new(hosts(&["github.com"]), 0, "repo");
        view.search();

        view.searched(Ok(vec![found("owner/one"), found("owner/two")]));

        let screen = screen(&mut view);
        assert!(screen.contains("> owner/one  About owner/one"), "{screen}");
        assert!(screen.contains("2 repositories"), "{screen}");
        view.on_key(key(KeyCode::Down));
        assert_eq!(
            view.on_key(key(KeyCode::Enter)),
            Action::Select {
                host: "github.com".into(),
                repository: found("owner/two").repository
            }
        );
    }

    #[test]
    fn typing_in_the_results_edits_the_query() {
        let mut view = SearchView::new(hosts(&["github.com"]), 0, "repo");
        view.search();
        view.searched(Ok(vec![found("owner/one")]));

        type_text(&mut view, "s");

        assert_eq!(view.focus, Focus::Query);
        assert_eq!(view.query, "repos");
        // Above the first result is the query, below it the results.
        view.on_key(key(KeyCode::Down));
        assert_eq!(view.focus, Focus::Results);
        view.on_key(key(KeyCode::Up));
        assert_eq!(view.focus, Focus::Query);
    }

    #[test]
    fn search_is_canceled_by_escape() {
        let mut view = SearchView::new(hosts(&["github.com"]), 0, "repo");
        view.search();

        assert_eq!(view.on_key(key(KeyCode::Esc)), Action::Cancel);
        assert!(screen(&mut view).contains("Search canceled"));
        assert_eq!(view.on_key(key(KeyCode::Esc)), Action::Quit);
    }

    #[test]
    fn failure_is_shown() {
        let mut view = SearchView::new(hosts(&["github.com"]), 0, "repo");
        view.search();

        view.searched(Err("API rate limit exceeded".into()));

        assert!(screen(&mut view).contains("Error: API rate limit exceeded"));
        assert_eq!(view.focus, Focus::Query);
    }

    #[test]
    fn tab_switches_the_forge() {
        let mut view = SearchView::new(
            hosts(&["github.com", "github.example"]),
            0,
            "repo",
        );
        view.search();

        assert_eq!(view.on_key(key(KeyCode::Tab)), Action::Cancel);
        assert_eq!(
            view.on_key(key(KeyCode::Enter)),
            Action::Search {
                host: "github.example".into(),
                query: "repo".into()
            }
        );
    }
}
