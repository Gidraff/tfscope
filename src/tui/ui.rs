use super::theme;
use crate::parser::{Action, ResourceNode};
use crate::tui::app::{
    App, BlastEntry, FocusPane, PaletteCommand, ResourceListRow, TopologyDirection, TopologyEntry,
};
use crate::tui::components::{diff_lines, HeaderBanner, HEADER_HEIGHT};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{
        Block, BorderType, Borders, Clear, List, ListItem, Paragraph, Scrollbar,
        ScrollbarOrientation, ScrollbarState, Wrap,
    },
    Frame,
};

pub fn draw(frame: &mut Frame<'_>, app: &mut App) {
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(HEADER_HEIGHT),
            Constraint::Min(3),
            Constraint::Length(1),
        ])
        .split(frame.area());
    let panes = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(27),
            Constraint::Percentage(46),
            Constraint::Percentage(27),
        ])
        .split(areas[1]);

    draw_resources(frame, app, panes[0]);
    if app.topology_view_enabled() {
        draw_topology(
            frame,
            app,
            Rect {
                x: panes[1].x,
                y: panes[1].y,
                width: panes[1].width.saturating_add(panes[2].width),
                height: panes[1].height,
            },
        );
    } else {
        draw_diff(
            frame,
            app.selected_resource(),
            app.show_secrets,
            app.diff_scroll,
            app.selected_resource()
                .is_some_and(|resource| app.is_high_risk(&resource.address)),
            app.focused_pane == FocusPane::Diff,
            panes[1],
        );
        draw_blast_radius(frame, app, panes[2]);
    }
    frame.render_widget(HeaderBanner::new(app), areas[0]);
    frame.render_widget(Paragraph::new(app.footer_text()), areas[2]);
    if app.help_visible() {
        draw_help_modal(frame);
    }
    if app.command_palette_active() {
        draw_command_palette(frame, app);
    }
}

fn draw_resources(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let simulation = app.simulation_result();
    let items = app
        .visible_rows()
        .iter()
        .filter_map(|row| match row {
            ResourceListRow::ModuleHeader {
                module,
                collapsed,
                action_summary,
            } => {
                let marker = if *collapsed { "▸" } else { "▾" };
                Some(ListItem::new(Line::from(Span::styled(
                    format!("{marker} {module} ({action_summary})"),
                    theme::module_header(),
                ))))
            }
            ResourceListRow::Resource { address, indented } => {
                let resource = app.graph.resource(address)?;
                let mut spans = vec![
                    Span::raw(if *indented { "  " } else { "" }),
                    Span::styled(
                        format!("{} ", resource.action.symbol()),
                        action_style(&resource.action),
                    ),
                    Span::raw(resource.address.clone()),
                ];
                if simulation.root_taints.contains(&resource.address) {
                    spans.push(Span::styled(" [TAINT -/+]", theme::taint_badge()));
                } else if simulation.cascaded.contains(&resource.address) {
                    spans.push(Span::styled(" [CASCADE -/+]", theme::cascade_badge()));
                }
                if app.is_high_risk(address) {
                    spans.push(Span::styled(" [HIGH RISK]", theme::risk_badge()));
                }
                Some(ListItem::new(Line::from(spans)))
            }
        })
        .collect::<Vec<_>>();

    let list = List::new(items)
        .block(pane_block(
            app.resources_title(),
            app.focused_pane == FocusPane::Resources,
        ))
        .highlight_style(theme::resource_selection())
        .highlight_symbol("▌  ");
    frame.render_stateful_widget(list, area, &mut app.list_state);
}

fn draw_diff(
    frame: &mut Frame<'_>,
    resource: Option<&ResourceNode>,
    show_secrets: bool,
    diff_scroll: u16,
    high_risk: bool,
    focused: bool,
    area: Rect,
) {
    let title = resource.map_or_else(
        || " Diff ".to_owned(),
        |resource| {
            let risk_badge = if high_risk { " [HIGH RISK]" } else { "" };
            format!(
                " Diff · {} {}{risk_badge} ",
                resource.action.symbol(),
                resource.address
            )
        },
    );
    let lines = resource.map_or_else(
        || vec![Line::from("Select a resource to inspect its changes.")],
        |resource| {
            let mut lines = vec![Line::from(format!(
                "{} · {} ({})",
                resource.resource_type, resource.name, resource.provider
            ))];
            lines.extend(diff_lines(resource, show_secrets));
            lines
        },
    );
    let block = pane_block(title, focused);
    let content_area = block.inner(area);
    frame.render_widget(block, area);
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(0)])
        .split(content_area);
    let metadata = resource.map_or_else(
        || vec![Line::from("Resource metadata"), Line::default()],
        |resource| {
            vec![
                Line::from(Span::styled(
                    format!("{} · {}", resource.resource_type, resource.name),
                    theme::pane_title(focused),
                )),
                Line::from(Span::styled(
                    resource.provider.clone(),
                    Style::default().fg(theme::PANE_INACTIVE_BORDER),
                )),
            ]
        },
    );
    frame.render_widget(Paragraph::new(metadata), sections[0]);

    let viewport_height = usize::from(sections[1].height);
    let visible_lines = wrapped_line_count(&lines, sections[1].width);
    let has_scrollbar = visible_lines > viewport_height && sections[1].width > 0;
    let scrollbar_width = u16::from(has_scrollbar);
    let paragraph_area = Rect {
        width: sections[1].width.saturating_sub(scrollbar_width),
        ..sections[1]
    };
    let content_length = wrapped_line_count(&lines, paragraph_area.width);
    let max_scroll = content_length.saturating_sub(viewport_height);
    let scroll_position = usize::from(diff_scroll).min(max_scroll);
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((scroll_position as u16, 0)),
        paragraph_area,
    );
    if has_scrollbar {
        let mut scrollbar_state = ScrollbarState::new(content_length)
            .position(scroll_position)
            .viewport_content_length(viewport_height);
        frame.render_stateful_widget(
            Scrollbar::new(ScrollbarOrientation::VerticalRight)
                .begin_symbol(Some("↑"))
                .end_symbol(Some("↓"))
                .track_symbol(Some("│"))
                .thumb_symbol("█")
                .thumb_style(theme::pane_title(focused))
                .track_style(theme::pane_border(false)),
            sections[1],
            &mut scrollbar_state,
        );
    }
}

fn wrapped_line_count(lines: &[Line<'_>], width: u16) -> usize {
    let width = usize::from(width.max(1));
    lines
        .iter()
        .map(|line| line.width().max(1).div_ceil(width))
        .sum()
}

fn draw_help_modal(frame: &mut Frame<'_>) {
    let area = centered_rect(68, 34, frame.area());
    let help = vec![
        Line::from(Span::styled("Navigation", theme::pane_title(true))),
        Line::from("  j/k, ↑/↓      Move through resources or blast radius"),
        Line::from("  Home/End      First or last resource"),
        Line::from("  Tab, h/l      Switch panes"),
        Line::from("  Enter         Toggle module or inspect blast-radius node"),
        Line::from("  q             Quit"),
        Line::from(""),
        Line::from(Span::styled("Filters", theme::pane_title(true))),
        Line::from("  /             Search resources"),
        Line::from("  1-4           Filter by create, update, delete, replace"),
        Line::from("  5             Show drifted resources"),
        Line::from("  r             Sort by risk"),
        Line::from("  0 / Esc       Reset filters (Esc exits when none are active)"),
        Line::from(""),
        Line::from(Span::styled("Simulation", theme::pane_title(true))),
        Line::from("  d / D         Toggle selected taint / clear all taints"),
        Line::from(""),
        Line::from(Span::styled("Views", theme::pane_title(true))),
        Line::from("  m             Toggle module grouping"),
        Line::from("  Space, c/C    Toggle module / collapse or expand all"),
        Line::from("  J/K           Scroll inspector"),
        Line::from("  Ctrl+d/u      Scroll inspector by page"),
        Line::from("  s             Toggle secret redaction"),
        Line::from("  g / j/k / Enter  Topology / select node / re-center"),
        Line::from("  [ / ]         Navigate inspection history"),
        Line::from("  : / Ctrl+p     Open the command palette"),
        Line::from("  ?             Toggle this help"),
        Line::from(""),
        Line::from(Span::styled("Export", theme::pane_title(true))),
        Line::from("  e             Export tfscope-impact.md"),
        Line::from(""),
        Line::from(Span::styled(
            "Esc or ? closes this help",
            theme::pane_border(false),
        )),
    ];
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(help).block(
            Block::default()
                .title(" Keybindings ")
                .title_style(theme::pane_title(true))
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(theme::pane_border(true))
                .style(Style::default().bg(Color::Rgb(15, 23, 42))),
        ),
        area,
    );
}

fn draw_command_palette(frame: &mut Frame<'_>, app: &App) {
    let area = centered_rect(76, 17, frame.area());
    let block = Block::default()
        .title(" Command Palette · Enter run · Esc cancel ")
        .title_style(theme::pane_title(true))
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::pane_border(true))
        .style(Style::default().bg(Color::Rgb(15, 23, 42)));
    let content_area = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Length(1),
            Constraint::Min(0),
        ])
        .split(content_area);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(": ", theme::pane_title(true)),
            Span::raw(app.palette_query()),
        ])),
        sections[0],
    );
    frame.render_widget(
        Paragraph::new("Type to fuzzy-filter available commands"),
        sections[1],
    );

    let items = app.palette_matches().map(palette_item).collect::<Vec<_>>();
    let items = if items.is_empty() {
        vec![ListItem::new("No matching commands")]
    } else {
        items
    };
    let mut list_state = ratatui::widgets::ListState::default();
    list_state.select(app.palette_selected_index());
    frame.render_stateful_widget(
        List::new(items)
            .highlight_style(theme::resource_selection())
            .highlight_symbol("› "),
        sections[2],
        &mut list_state,
    );
}

fn palette_item(command: PaletteCommand) -> ListItem<'static> {
    ListItem::new(Line::from(vec![
        Span::styled(command.name, theme::pane_title(true)),
        Span::raw("  "),
        Span::styled(
            command.description,
            Style::default().fg(theme::PANE_INACTIVE_BORDER),
        ),
    ]))
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let width = width.min(area.width.saturating_sub(2));
    let height = height.min(area.height.saturating_sub(2));
    Rect {
        x: area.x + area.width.saturating_sub(width) / 2,
        y: area.y + area.height.saturating_sub(height) / 2,
        width,
        height,
    }
}

fn draw_blast_radius(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let sections = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(45), Constraint::Percentage(55)])
        .split(area);
    let focused = app.focused_pane == FocusPane::BlastRadius;
    let mut upstream_state = ratatui::widgets::ListState::default();
    upstream_state.select(if focused {
        app.upstream_selection()
    } else {
        None
    });
    let upstream_items = app
        .upstream_entries
        .iter()
        .enumerate()
        .map(|(index, entry)| blast_item(entry, index, &app.upstream_entries, app))
        .collect::<Vec<_>>();
    frame.render_stateful_widget(
        List::new(if upstream_items.is_empty() {
            vec![ListItem::new("(none)")]
        } else {
            upstream_items
        })
        .block(pane_block(" Upstream Dependencies (depends_on) ", focused))
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("› "),
        sections[0],
        &mut upstream_state,
    );

    let mut downstream_state = ratatui::widgets::ListState::default();
    downstream_state.select(if focused {
        app.downstream_selection()
    } else {
        None
    });
    let downstream_items = app
        .downstream_entries
        .iter()
        .enumerate()
        .map(|(index, entry)| blast_item(entry, index, &app.downstream_entries, app))
        .collect::<Vec<_>>();
    let affected_count = app.downstream_entries.len().saturating_sub(1);
    frame.render_stateful_widget(
        List::new(downstream_items)
            .block(pane_block(
                format!(" Downstream Blast Radius ({} affected) ", affected_count),
                focused,
            ))
            .highlight_style(
                Style::default()
                    .bg(Color::DarkGray)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("› "),
        sections[1],
        &mut downstream_state,
    );
}

fn draw_topology(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let center = app
        .selected_resource()
        .map_or_else(|| "none".to_owned(), |resource| resource.address.clone());
    let items = app
        .topology_entries
        .iter()
        .map(|entry| topology_item(entry, app))
        .collect::<Vec<_>>();
    let items = if items.is_empty() {
        vec![ListItem::new(
            "Select a resource to view its local topology.",
        )]
    } else {
        items
    };
    frame.render_stateful_widget(
        List::new(items)
            .block(pane_block(
                format!(" Local Dependency Topology · {center} "),
                app.focused_pane == FocusPane::Topology,
            ))
            .highlight_style(theme::resource_selection())
            .highlight_symbol("▌  "),
        area,
        &mut app.topology_list_state,
    );
}

fn topology_item(entry: &TopologyEntry, app: &App) -> ListItem<'static> {
    let prefix = match entry.direction {
        TopologyDirection::Upstream => {
            format!("{}↑ ", "  ".repeat(entry.depth.saturating_sub(1)))
        }
        TopologyDirection::Center => "● ".to_owned(),
        TopologyDirection::Downstream => {
            format!("{}↓ ", "  ".repeat(entry.depth.saturating_sub(1)))
        }
    };
    let action = app
        .graph
        .resource(&entry.address)
        .map(|resource| {
            Span::styled(
                format!("{} ", resource.action.symbol()),
                action_style(&resource.action),
            )
        })
        .unwrap_or_else(|| Span::raw("  "));
    ListItem::new(Line::from(vec![
        Span::styled(prefix, theme::blast_prefix()),
        action,
        Span::raw(entry.address.clone()),
    ]))
}

fn blast_item(
    entry: &BlastEntry,
    index: usize,
    entries: &[BlastEntry],
    app: &App,
) -> ListItem<'static> {
    let prefix = if entry.depth == 0 {
        "● ".to_owned()
    } else {
        let last = !matches!(entries.get(index + 1), Some(next) if next.depth == entry.depth);
        format!(
            "{}{} ",
            "  ".repeat(entry.depth.saturating_sub(1)),
            if last { "└─" } else { "├─" }
        )
    };
    let action = app
        .graph
        .resource(&entry.address)
        .map(|resource| {
            Span::styled(
                format!("{} ", resource.action.symbol()),
                action_style(&resource.action),
            )
        })
        .unwrap_or_else(|| Span::raw("  "));
    ListItem::new(Line::from(vec![
        Span::styled(prefix, theme::blast_prefix()),
        action,
        Span::raw(entry.address.clone()),
    ]))
}

fn pane_block<'a>(title: impl Into<Line<'a>>, focused: bool) -> Block<'a> {
    let border_type = if focused {
        BorderType::Rounded
    } else {
        BorderType::Plain
    };
    Block::default()
        .title(title)
        .title_style(theme::pane_title(focused))
        .borders(Borders::ALL)
        .border_type(border_type)
        .border_style(theme::pane_border(focused))
}

fn action_style(action: &Action) -> Style {
    let color = match action {
        Action::Create => theme::ACTION_CREATE,
        Action::Update => theme::ACTION_UPDATE,
        Action::Delete => theme::ACTION_DESTROY,
        Action::Replace => theme::ACTION_REPLACE,
        Action::Read => theme::ACTION_READ,
        Action::NoOp => theme::ACTION_NO_OP,
    };
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        graph::DependencyGraph,
        parser::{Action, ResourceNode},
    };
    use ratatui::{backend::TestBackend, Terminal};
    use serde_json::Value;

    #[test]
    fn draw_handles_compact_terminal_dimensions() {
        let mut terminal = Terminal::new(TestBackend::new(40, 8)).unwrap();
        let mut app = App::new(DependencyGraph::default(), "plan.json");

        terminal.draw(|frame| draw(frame, &mut app)).unwrap();
    }

    #[test]
    fn high_risk_badge_appears_in_resource_list_and_inspector_title() {
        let graph = DependencyGraph::new(vec![ResourceNode {
            address: "aws_db_instance.orders".to_owned(),
            resource_type: "aws_db_instance".to_owned(),
            name: "orders".to_owned(),
            provider: "test".to_owned(),
            action: Action::Replace,
            before: Value::Null,
            after: Value::Null,
            before_sensitive: Value::Null,
            after_sensitive: Value::Null,
            depends_on: Vec::new(),
            drifted: false,
        }]);
        let mut app = App::new(graph, "plan.json");
        let mut terminal = Terminal::new(TestBackend::new(160, 30)).unwrap();

        terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert_eq!(rendered.matches("[HIGH RISK]").count(), 2);
    }

    #[test]
    fn help_overlay_lists_keybindings_by_category() {
        let mut app = App::new(DependencyGraph::default(), "plan.json");
        app.toggle_help();
        let mut terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();

        terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        for expected in [
            "Navigation",
            "Filters",
            "Simulation",
            "Views",
            "Export",
            "j/k",
            "Esc or ?",
        ] {
            assert!(rendered.contains(expected), "missing {expected}");
        }
    }

    #[test]
    fn inspector_metadata_stays_pinned_and_scrollbar_appears_for_long_state() {
        let resources = crate::parser::parse_terraform_json(include_str!(
            "../../tests/fixtures/complex_state.json"
        ))
        .unwrap();
        let graph = DependencyGraph::new(resources);
        let mut app = App::new(graph, "complex_state.json");
        app.select_next();
        app.select_next();
        app.diff_scroll = 8;
        let mut terminal = Terminal::new(TestBackend::new(120, 32)).unwrap();

        terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("aws_db_instance · orders"));
        assert!(rendered.contains("registry.terraform.io/hashicorp/aws"));
        assert!(rendered.contains("█"));
        assert!(!rendered.contains("fixture-only-not-a-real-password"));
    }

    #[test]
    fn topology_view_renders_center_and_connected_resources() {
        let graph = DependencyGraph::new(vec![
            test_resource("aws_vpc.root", &[]),
            test_resource("aws_subnet.middle", &["aws_vpc.root"]),
            test_resource("aws_instance.leaf", &["aws_subnet.middle"]),
        ]);
        let mut app = App::new(graph, "plan.json");
        app.toggle_topology_view();
        app.select_topology_next();
        app.recenter_on_topology_selection();
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();

        terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Local Dependency Topology"));
        assert!(rendered.contains("aws_vpc.root"));
        assert!(rendered.contains("aws_subnet.middle"));
        assert!(rendered.contains("aws_instance.leaf"));
        assert!(rendered.contains("↑"));
        assert!(rendered.contains("↓"));
    }

    #[test]
    fn command_palette_overlay_shows_fuzzy_matches() {
        let mut app = App::new(DependencyGraph::default(), "plan.json");
        app.begin_palette();
        for character in "sort risk".chars() {
            app.append_palette_char(character);
        }
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();

        terminal.draw(|frame| draw(frame, &mut app)).unwrap();

        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Command Palette"));
        assert!(rendered.contains("Sort by risk"));
        assert!(!rendered.contains("Clear simulated taints"));
    }

    fn test_resource(address: &str, depends_on: &[&str]) -> ResourceNode {
        ResourceNode {
            address: address.to_owned(),
            resource_type: address.split('.').next().unwrap().to_owned(),
            name: address.split('.').nth(1).unwrap().to_owned(),
            provider: "test".to_owned(),
            action: Action::NoOp,
            before: Value::Null,
            after: Value::Null,
            before_sensitive: Value::Null,
            after_sensitive: Value::Null,
            depends_on: depends_on
                .iter()
                .map(|dependency| (*dependency).to_owned())
                .collect(),
            drifted: false,
        }
    }
}
