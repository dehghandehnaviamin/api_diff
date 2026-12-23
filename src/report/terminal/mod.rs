use crate::diff::{Change, ChangeCategory, DiffReport, Severity};
use crate::errors::{Result, SpecquakeError};
use crate::theme::terminal as theme;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Tabs, Wrap};
use ratatui::Frame;
use std::io;
use std::time::{Duration, Instant};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ViewTab {
    Summary,
    Changes,
    Diff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Filter {
    All,
    Breaking,
    Warnings,
    Added,
    Removed,
    Auth,
    Schemas,
    Endpoints,
}

impl Filter {
    const ALL: [Self; 8] = [
        Self::All,
        Self::Breaking,
        Self::Warnings,
        Self::Added,
        Self::Removed,
        Self::Auth,
        Self::Schemas,
        Self::Endpoints,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Breaking => "Breaking",
            Self::Warnings => "Warnings",
            Self::Added => "Added",
            Self::Removed => "Removed",
            Self::Auth => "Auth",
            Self::Schemas => "Schemas",
            Self::Endpoints => "Endpoints",
        }
    }

    fn matches(self, change: &Change) -> bool {
        match self {
            Self::All => true,
            Self::Breaking => {
                matches!(
                    change.severity,
                    Severity::Breaking | Severity::LikelyBreaking
                )
            }
            Self::Warnings => change.severity == Severity::Warning,
            Self::Added => change.kind == crate::diff::ChangeKind::Added,
            Self::Removed => change.kind == crate::diff::ChangeKind::Removed,
            Self::Auth => matches!(
                change.category,
                ChangeCategory::Authentication | ChangeCategory::SecurityScheme
            ),
            Self::Schemas => change.category == ChangeCategory::Schema,
            Self::Endpoints => {
                matches!(
                    change.category,
                    ChangeCategory::Endpoint | ChangeCategory::Method
                )
            }
        }
    }
}

pub struct App {
    report: DiffReport,
    filtered_indices: Vec<usize>,
    list_state: ListState,
    tab: ViewTab,
    filter: Filter,
    search: String,
    search_mode: bool,
    help_visible: bool,
    command_palette: bool,
    command_input: String,
    last_tick: Instant,
    spinner_frame: usize,
}

impl App {
    fn new(report: DiffReport) -> Self {
        let mut app = Self {
            report,
            filtered_indices: Vec::new(),
            list_state: ListState::default(),
            tab: ViewTab::Changes,
            filter: Filter::All,
            search: String::new(),
            search_mode: false,
            help_visible: false,
            command_palette: false,
            command_input: String::new(),
            last_tick: Instant::now(),
            spinner_frame: 0,
        };
        app.refresh_filter();
        app
    }

    fn refresh_filter(&mut self) {
        let search_lower = self.search.to_lowercase();
        self.filtered_indices = self
            .report
            .changes
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                self.filter.matches(c)
                    && (search_lower.is_empty()
                        || c.path.to_lowercase().contains(&search_lower)
                        || c.title.to_lowercase().contains(&search_lower)
                        || c.reason.to_lowercase().contains(&search_lower)
                        || c.severity.label().to_lowercase().contains(&search_lower))
            })
            .map(|(i, _)| i)
            .collect();

        if self.filtered_indices.is_empty() {
            self.list_state.select(None);
        } else if self.list_state.selected().is_none() {
            self.list_state.select(Some(0));
        } else {
            let current = self.list_state.selected().unwrap_or(0);
            if current >= self.filtered_indices.len() {
                self.list_state
                    .select(Some(self.filtered_indices.len() - 1));
            }
        }
    }

    fn selected_change(&self) -> Option<&Change> {
        self.list_state
            .selected()
            .and_then(|i| self.filtered_indices.get(i))
            .and_then(|&idx| self.report.changes.get(idx))
    }

    fn tick(&mut self) {
        if self.last_tick.elapsed() >= Duration::from_millis(120) {
            self.spinner_frame = (self.spinner_frame + 1) % 4;
            self.last_tick = Instant::now();
        }
    }

    fn on_key(&mut self, key: KeyEvent) -> bool {
        if self.command_palette {
            return self.handle_command_key(key);
        }
        if self.search_mode {
            return self.handle_search_key(key);
        }

        match key.code {
            KeyCode::Char('q') => return true,
            KeyCode::Char('?') | KeyCode::F(1) => self.help_visible = !self.help_visible,
            KeyCode::Char('p') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.command_palette = true;
                self.command_input.clear();
            }
            KeyCode::Char('/') => {
                self.search_mode = true;
            }
            KeyCode::Char('1') => self.tab = ViewTab::Summary,
            KeyCode::Char('2') => self.tab = ViewTab::Changes,
            KeyCode::Char('3') => self.tab = ViewTab::Diff,
            KeyCode::Tab => {
                self.tab = match self.tab {
                    ViewTab::Summary => ViewTab::Changes,
                    ViewTab::Changes => ViewTab::Diff,
                    ViewTab::Diff => ViewTab::Summary,
                };
            }
            KeyCode::Char('j') | KeyCode::Down => {
                self.list_state.select_next();
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.list_state.select_previous();
            }
            KeyCode::Char('g') => {
                if self.filtered_indices.is_empty() {
                    self.list_state.select(None);
                } else {
                    self.list_state.select(Some(0));
                }
            }
            KeyCode::Char('G') => {
                if !self.filtered_indices.is_empty() {
                    self.list_state
                        .select(Some(self.filtered_indices.len() - 1));
                }
            }
            KeyCode::Char('f') => {
                let idx = Filter::ALL
                    .iter()
                    .position(|&f| f == self.filter)
                    .unwrap_or(0);
                self.filter = Filter::ALL[(idx + 1) % Filter::ALL.len()];
                self.refresh_filter();
            }
            KeyCode::Esc => {
                self.help_visible = false;
            }
            _ => {}
        }
        false
    }

    fn handle_search_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => {
                self.search_mode = false;
                self.search.clear();
                self.refresh_filter();
            }
            KeyCode::Enter => {
                self.search_mode = false;
                self.refresh_filter();
            }
            KeyCode::Backspace => {
                self.search.pop();
                self.refresh_filter();
            }
            KeyCode::Char(c) => {
                self.search.push(c);
                self.refresh_filter();
            }
            _ => {}
        }
        false
    }

    fn handle_command_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Esc => self.command_palette = false,
            KeyCode::Enter => {
                match self.command_input.as_str() {
                    "breaking" => self.filter = Filter::Breaking,
                    "warnings" => self.filter = Filter::Warnings,
                    "all" => self.filter = Filter::All,
                    "summary" => self.tab = ViewTab::Summary,
                    "quit" | "q" => return true,
                    _ => {}
                }
                self.refresh_filter();
                self.command_palette = false;
            }
            KeyCode::Backspace => {
                self.command_input.pop();
            }
            KeyCode::Char(c) => {
                self.command_input.push(c);
            }
            _ => {}
        }
        false
    }
}

pub fn run(report: DiffReport) -> Result<()> {
    enable_raw_mode().map_err(|e| SpecquakeError::Terminal(e.to_string()))?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen).map_err(|e| SpecquakeError::Terminal(e.to_string()))?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal =
        ratatui::Terminal::new(backend).map_err(|e| SpecquakeError::Terminal(e.to_string()))?;

    let mut app = App::new(report);
    let mut should_quit = false;

    while !should_quit {
        terminal
            .draw(|f| draw(f, &mut app))
            .map_err(|e| SpecquakeError::Terminal(e.to_string()))?;

        if event::poll(Duration::from_millis(50))
            .map_err(|e| SpecquakeError::Terminal(e.to_string()))?
        {
            if let Event::Key(key) =
                event::read().map_err(|e| SpecquakeError::Terminal(e.to_string()))?
            {
                should_quit = app.on_key(key);
            }
        }
        app.tick();
    }

    disable_raw_mode().map_err(|e| SpecquakeError::Terminal(e.to_string()))?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)
        .map_err(|e| SpecquakeError::Terminal(e.to_string()))?;
    terminal
        .show_cursor()
        .map_err(|e| SpecquakeError::Terminal(e.to_string()))?;
    Ok(())
}

fn draw(f: &mut Frame, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(0),
            Constraint::Length(2),
        ])
        .split(f.area());

    draw_header(f, chunks[0], app);
    draw_body(f, chunks[1], app);
    draw_status(f, chunks[2], app);

    if app.help_visible {
        draw_help(f);
    }
    if app.command_palette {
        draw_command_palette(f, app);
    }
    if app.search_mode {
        draw_search_bar(f, app);
    }
}

fn draw_header(f: &mut Frame, area: Rect, app: &App) {
    let titles = vec!["① Summary", "② Changes", "③ Diff"];
    let selected = match app.tab {
        ViewTab::Summary => 0,
        ViewTab::Changes => 1,
        ViewTab::Diff => 2,
    };
    let tabs = Tabs::new(titles)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" specquake ")
                .title_style(theme::accent().add_modifier(Modifier::BOLD))
                .border_style(Style::default().fg(ratatui::style::Color::DarkGray)),
        )
        .select(selected)
        .style(Style::default().fg(ratatui::style::Color::Gray))
        .highlight_style(
            theme::accent()
                .add_modifier(Modifier::BOLD)
                .bg(ratatui::style::Color::Rgb(30, 30, 40)),
        );
    f.render_widget(tabs, area);
}

fn draw_body(f: &mut Frame, area: Rect, app: &mut App) {
    match app.tab {
        ViewTab::Summary => draw_summary(f, area, app),
        ViewTab::Changes => draw_changes(f, area, app),
        ViewTab::Diff => draw_diff(f, area, app),
    }
}

fn draw_summary(f: &mut Frame, area: Rect, app: &App) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(area);

    let score = app.report.compatibility.score;
    let spinner = ["⠋", "⠙", "⠹", "⠸"][app.spinner_frame];
    let summary = vec![
        Line::from(vec![
            Span::styled("◆ ", theme::accent()),
            Span::styled(
                format!(
                    "{} → {}",
                    app.report.old_api.title, app.report.new_api.title
                ),
                Style::default().add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(vec![
            Span::raw("Compatibility Score: "),
            Span::styled(
                format!("{score}/100"),
                Style::default()
                    .fg(if score >= 80 {
                        ratatui::style::Color::Green
                    } else if score >= 50 {
                        ratatui::style::Color::Yellow
                    } else {
                        ratatui::style::Color::Red
                    })
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(format!(
            "Risk Level: {}",
            app.report.compatibility.risk_level.label()
        )),
        Line::from(format!(
            "Confidence: {:.0}%",
            app.report.compatibility.confidence * 100.0
        )),
        Line::from(format!(
            "Version: {} — {}",
            app.report.version_recommendation.bump.label(),
            app.report.version_recommendation.reason
        )),
        Line::from(""),
        Line::from(format!(
            "Breaking: {}  Likely: {}  Warnings: {}",
            app.report.compatibility.breaking_count,
            app.report.compatibility.likely_breaking_count,
            app.report.compatibility.warning_count
        )),
        Line::from(format!(
            "Total changes: {}",
            app.report.statistics.total_changes
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(spinner, theme::accent()),
            Span::raw(" Ready"),
        ]),
    ];

    let left = Paragraph::new(summary)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Executive Summary "),
        )
        .wrap(Wrap { trim: true });
    f.render_widget(left, chunks[0]);

    let mut stats_lines = vec![Line::from("Statistics")];
    for (sev, count) in &app.report.statistics.by_severity {
        stats_lines.push(Line::from(vec![
            Span::styled(format!("{} ", sev.icon()), theme::severity_style(*sev)),
            Span::raw(format!("{}: {count}", sev.label())),
        ]));
    }
    stats_lines.push(Line::from(""));
    stats_lines.push(Line::from(format!(
        "Endpoints +{} / -{} / ~{}",
        app.report.statistics.endpoints_added,
        app.report.statistics.endpoints_removed,
        app.report.statistics.endpoints_modified,
    )));

    let right = Paragraph::new(stats_lines)
        .block(Block::default().borders(Borders::ALL).title(" Breakdown "))
        .wrap(Wrap { trim: true });
    f.render_widget(right, chunks[1]);
}

fn draw_changes(f: &mut Frame, area: Rect, app: &mut App) {
    let chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(38), Constraint::Percentage(62)])
        .split(area);

    let items: Vec<ListItem> = app
        .filtered_indices
        .iter()
        .filter_map(|&idx| app.report.changes.get(idx))
        .map(|change| {
            let sev_style = theme::severity_style(change.severity);
            ListItem::new(vec![
                Line::from(vec![
                    Span::styled(format!("{} ", change.severity.icon()), sev_style),
                    Span::styled(
                        truncate(&change.title, 28),
                        Style::default().add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(Span::styled(truncate(&change.path, 36), theme::muted())),
            ])
        })
        .collect();

    let sidebar = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" Changes [{}] ", app.filter.label())),
        )
        .highlight_style(
            Style::default()
                .bg(ratatui::style::Color::Rgb(35, 35, 50))
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");
    f.render_stateful_widget(sidebar, chunks[0], &mut app.list_state);

    if let Some(change) = app.selected_change() {
        let details = vec![
            Line::from(vec![
                Span::styled(
                    change.severity.label(),
                    theme::severity_style(change.severity).add_modifier(Modifier::BOLD),
                ),
                Span::raw(format!(
                    " · {} · {}",
                    change.category.label(),
                    change.kind.label()
                )),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Path: ", theme::muted()),
                Span::raw(&change.path),
            ]),
            Line::from(""),
            Line::from(Span::styled(
                &change.title,
                Style::default().add_modifier(Modifier::BOLD),
            )),
            Line::from(change.reason.as_str()),
            Line::from(""),
            Line::from(vec![
                Span::styled("Old: ", theme::muted()),
                Span::raw(change.old_value.as_deref().unwrap_or("—")),
            ]),
            Line::from(vec![
                Span::styled("New: ", theme::muted()),
                Span::raw(change.new_value.as_deref().unwrap_or("—")),
            ]),
            Line::from(""),
            Line::from(vec![
                Span::styled("Impact: ", theme::accent()),
                Span::raw(&change.impact),
            ]),
            Line::from(vec![
                Span::styled("Fix: ", theme::accent()),
                Span::raw(&change.recommendation),
            ]),
        ];
        let panel = Paragraph::new(details)
            .block(Block::default().borders(Borders::ALL).title(" Details "))
            .wrap(Wrap { trim: true });
        f.render_widget(panel, chunks[1]);
    } else {
        let empty = Paragraph::new("No changes match current filter.")
            .block(Block::default().borders(Borders::ALL).title(" Details "));
        f.render_widget(empty, chunks[1]);
    }
}

fn draw_diff(f: &mut Frame, area: Rect, app: &App) {
    if let Some(change) = app.selected_change() {
        let chunks = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area);

        let old_panel = Paragraph::new(change.old_value.as_deref().unwrap_or("(none)"))
            .style(Style::default().fg(ratatui::style::Color::Red))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" Old ")
                    .border_style(Style::default().fg(ratatui::style::Color::Red)),
            )
            .wrap(Wrap { trim: true });
        let new_panel = Paragraph::new(change.new_value.as_deref().unwrap_or("(none)"))
            .style(Style::default().fg(ratatui::style::Color::Green))
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(" New ")
                    .border_style(Style::default().fg(ratatui::style::Color::Green)),
            )
            .wrap(Wrap { trim: true });
        f.render_widget(old_panel, chunks[0]);
        f.render_widget(new_panel, chunks[1]);
    } else {
        let empty = Paragraph::new("Select a change to view side-by-side diff.").block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Diff Viewer "),
        );
        f.render_widget(empty, area);
    }
}

fn draw_status(f: &mut Frame, area: Rect, app: &App) {
    let search_hint = if app.search.is_empty() {
        String::new()
    } else {
        format!(" │ Search: {}", app.search)
    };
    let status = format!(
        " j/k navigate │ f filter: {} │ / search │ Ctrl+P palette │ ? help │ q quit{} ",
        app.filter.label(),
        search_hint
    );
    let bar =
        Paragraph::new(status).style(Style::default().bg(ratatui::style::Color::Rgb(20, 20, 28)));
    f.render_widget(bar, area);
}

fn draw_help(f: &mut Frame) {
    let area = centered_rect(60, 60, f.area());
    f.render_widget(Clear, area);
    let help = Paragraph::new(vec![
        Line::from(Span::styled(
            "Keyboard Shortcuts",
            theme::accent().add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("j/k, ↑/↓   Navigate changes"),
        Line::from("g/G        Jump to top/bottom"),
        Line::from("1/2/3      Switch tabs"),
        Line::from("f          Cycle filters"),
        Line::from("/          Search"),
        Line::from("Ctrl+P     Command palette"),
        Line::from("?          Toggle help"),
        Line::from("q          Quit"),
        Line::from(""),
        Line::from(Span::styled("Press Esc to close", theme::muted())),
    ])
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Help ")
            .style(Style::default().bg(ratatui::style::Color::Rgb(18, 18, 26))),
    )
    .wrap(Wrap { trim: true });
    f.render_widget(help, area);
}

fn draw_command_palette(f: &mut Frame, app: &App) {
    let area = centered_rect(50, 20, f.area());
    f.render_widget(Clear, area);
    let palette = Paragraph::new(vec![
        Line::from(Span::styled("Command Palette", theme::accent())),
        Line::from(""),
        Line::from(format!("> {}", app.command_input)),
        Line::from(""),
        Line::from(Span::styled(
            "Commands: breaking, warnings, all, summary, quit",
            theme::muted(),
        )),
    ])
    .block(Block::default().borders(Borders::ALL).title(" Commands "));
    f.render_widget(palette, area);
}

fn draw_search_bar(f: &mut Frame, app: &App) {
    let area = Rect {
        x: f.area().x + 2,
        y: f.area().y + f.area().height.saturating_sub(4),
        width: f.area().width.saturating_sub(4),
        height: 3,
    };
    f.render_widget(Clear, area);
    let search = Paragraph::new(format!("/{}", app.search))
        .block(Block::default().borders(Borders::ALL).title(" Search "));
    f.render_widget(search, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn truncate(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut width = 0;
    for ch in s.chars() {
        let w = ch.width().unwrap_or(0);
        if width + w + 3 > max {
            out.push_str("...");
            break;
        }
        out.push(ch);
        width += w;
    }
    out
}
