use super::theme;
use crate::parser::{Action, ResourceNode};
use crate::tui::app::{App, BlastEntry, FocusPane, ResourceListRow};
use crate::tui::components::{diff_lines, HeaderBanner, HEADER_HEIGHT};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, List, ListItem, Paragraph, Wrap},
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
    frame.render_widget(HeaderBanner::new(app), areas[0]);
    frame.render_widget(Paragraph::new(app.footer_text()), areas[2]);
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
    frame.render_widget(
        Paragraph::new(lines)
            .block(pane_block(title, focused))
            .wrap(Wrap { trim: false })
            .scroll((diff_scroll, 0)),
        area,
    );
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
}
