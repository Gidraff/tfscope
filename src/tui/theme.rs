use ratatui::style::{Color, Modifier, Style};

pub const PANE_FOCUSED_BORDER: Color = Color::Rgb(72, 210, 245);
pub const PANE_INACTIVE_BORDER: Color = Color::Rgb(91, 108, 126);

pub const ACTION_CREATE: Color = Color::Rgb(91, 205, 147);
pub const ACTION_UPDATE: Color = Color::Rgb(239, 190, 89);
pub const ACTION_DESTROY: Color = Color::Rgb(245, 111, 105);
pub const ACTION_REPLACE: Color = Color::Rgb(198, 139, 255);
pub const ACTION_NO_OP: Color = Color::Rgb(129, 145, 162);
pub const ACTION_READ: Color = Color::Rgb(91, 195, 220);

pub const TAINT_BADGE: Color = Color::Rgb(245, 122, 190);
pub const CASCADE_BADGE: Color = Color::Rgb(245, 194, 92);
pub const RISK_BADGE: Color = Color::Rgb(245, 111, 105);

pub const SELECTION_BACKGROUND: Color = Color::Rgb(35, 49, 64);
pub const SELECTION_MARKER: Color = Color::Rgb(72, 210, 245);

pub fn pane_border(focused: bool) -> Style {
    let color = if focused {
        PANE_FOCUSED_BORDER
    } else {
        PANE_INACTIVE_BORDER
    };
    Style::default().fg(color)
}

pub fn pane_title(focused: bool) -> Style {
    let mut style = pane_border(focused);
    if focused {
        style = style.add_modifier(Modifier::BOLD);
    }
    style
}

pub fn resource_selection() -> Style {
    Style::default()
        .fg(SELECTION_MARKER)
        .bg(SELECTION_BACKGROUND)
        .add_modifier(Modifier::BOLD)
}

pub fn module_header() -> Style {
    Style::default()
        .fg(PANE_FOCUSED_BORDER)
        .add_modifier(Modifier::BOLD)
}

pub fn taint_badge() -> Style {
    Style::default()
        .fg(TAINT_BADGE)
        .add_modifier(Modifier::BOLD)
}

pub fn cascade_badge() -> Style {
    Style::default()
        .fg(CASCADE_BADGE)
        .add_modifier(Modifier::BOLD)
}

pub fn risk_badge() -> Style {
    Style::default().fg(RISK_BADGE).add_modifier(Modifier::BOLD)
}

pub fn blast_prefix() -> Style {
    Style::default().fg(CASCADE_BADGE)
}
