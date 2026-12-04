use crate::parser::{Action, ResourceNode};
use crate::tui::app::App;
use crate::tui::components::diff_lines;
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
    Frame,
};

pub fn draw(frame: &mut Frame<'_>, app: &mut App) {
    let areas = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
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
        panes[1],
    );
    draw_blast_radius(frame, app, panes[2]);
    frame.render_widget(Paragraph::new(app.summary_header()), areas[0]);
    frame.render_widget(Paragraph::new(app.footer_text()), areas[2]);
}

fn draw_resources(frame: &mut Frame<'_>, app: &mut App, area: Rect) {
    let items = app
        .graph
        .resources()
        .map(|resource| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{} ", resource.action.symbol()),
                    action_style(&resource.action),
                ),
                Span::raw(resource.address.clone()),
            ]))
        })
        .collect::<Vec<_>>();

    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" Resources ({}) ", app.graph.graph().node_count()))
                .borders(Borders::ALL),
        )
        .highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("› ");
    frame.render_stateful_widget(list, area, &mut app.list_state);
}

fn draw_diff(
    frame: &mut Frame<'_>,
    resource: Option<&ResourceNode>,
    show_secrets: bool,
    diff_scroll: u16,
    area: Rect,
) {
    let title = resource.map_or_else(
        || " Diff ".to_owned(),
        |resource| format!(" Diff · {} {} ", resource.action.symbol(), resource.address),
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
            .block(Block::default().title(title).borders(Borders::ALL))
            .wrap(Wrap { trim: false })
            .scroll((diff_scroll, 0)),
        area,
    );
}

fn draw_blast_radius(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let lines = app.selected_resource().map_or_else(
        || vec![Line::from("No resources loaded.")],
        |selected| {
            app.graph
                .blast_radius(&selected.address)
                .into_iter()
                .map(|resource| {
                    let marker = if resource.address == selected.address {
                        "● "
                    } else {
                        "  "
                    };
                    Line::from(vec![
                        Span::styled(marker, Style::default().fg(Color::Yellow)),
                        Span::styled(
                            format!("{} ", resource.action.symbol()),
                            action_style(&resource.action),
                        ),
                        Span::raw(resource.address.clone()),
                    ])
                })
                .collect()
        },
    );
    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .title(" Blast Radius ")
                    .borders(Borders::ALL),
            )
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn action_style(action: &Action) -> Style {
    let color = match action {
        Action::Create => Color::Green,
        Action::Update => Color::Yellow,
        Action::Delete => Color::Red,
        Action::Replace => Color::Magenta,
        Action::Read => Color::Cyan,
        Action::NoOp => Color::DarkGray,
    };
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}
