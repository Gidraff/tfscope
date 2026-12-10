use crate::tui::{app::App, theme};
use ratatui::{
    buffer::Buffer,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Widget},
};

const ART_WIDTH: usize = 9;
const ART_HEIGHT: usize = 9;
const ART_ROWS: usize = ART_HEIGHT.div_ceil(2);
const ART_PADDING: u16 = 1;
const BORDER_SIZE: u16 = 1;
const ART_FRAME_WIDTH: u16 = ART_WIDTH as u16 + 2 * (ART_PADDING + BORDER_SIZE);
pub const HEADER_HEIGHT: u16 = ART_ROWS as u16 + 2 * (ART_PADDING + BORDER_SIZE);
const SILVER: Color = Color::Rgb(148, 163, 184);
const CYAN: Color = Color::Rgb(56, 189, 248);
const GLINT: Color = Color::Rgb(224, 242, 254);
const SPARK: Color = Color::Rgb(251, 146, 60);
const PURPLE: Color = Color::Rgb(123, 66, 188);
const PURPLE_HIGHLIGHT: Color = Color::Rgb(168, 85, 247);

#[derive(Clone, Copy, Debug, Default)]
pub struct MagnifierArt;

impl Widget for MagnifierArt {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let frame = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Plain)
            .border_style(theme::pane_border(false));
        let padded_area = frame.inner(area);
        frame.render(area, buf);
        let art_area = Rect::new(
            padded_area.x.saturating_add(ART_PADDING),
            padded_area.y.saturating_add(ART_PADDING),
            padded_area.width.saturating_sub(2 * ART_PADDING),
            padded_area.height.saturating_sub(2 * ART_PADDING),
        );

        let pixels = magnifier_pixels();
        for y in 0..art_area.height.min(ART_ROWS as u16) {
            for x in 0..art_area.width.min(ART_WIDTH as u16) {
                let pixel_y = y as usize * 2;
                let top = pixels[pixel_y][x as usize];
                let bottom = if pixel_y + 1 < ART_HEIGHT {
                    pixels[pixel_y + 1][x as usize]
                } else {
                    None
                };
                let (symbol, style) = match (top, bottom) {
                    (Some(foreground), Some(background)) => {
                        ("▀", Style::default().fg(foreground).bg(background))
                    }
                    (Some(foreground), None) => ("▀", Style::default().fg(foreground)),
                    (None, Some(foreground)) => ("▄", Style::default().fg(foreground)),
                    (None, None) => continue,
                };
                buf.set_string(art_area.x + x, art_area.y + y, symbol, style);
            }
        }
    }
}

pub struct HeaderBanner<'a> {
    app: &'a App,
}

impl<'a> HeaderBanner<'a> {
    pub fn new(app: &'a App) -> Self {
        Self { app }
    }
}

impl Widget for HeaderBanner<'_> {
    fn render(self, area: Rect, buf: &mut Buffer) {
        let columns = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Length(ART_FRAME_WIDTH),
                Constraint::Length(2),
                Constraint::Min(0),
            ])
            .split(area);
        MagnifierArt.render(columns[0], buf);

        let target = self.app.source_name.clone();
        let selected = self
            .app
            .selected_resource()
            .map_or_else(|| "none".to_owned(), |resource| resource.address.clone());
        let affected = self.app.downstream_entries.len().saturating_sub(1);
        let lines = vec![
            Line::from(vec![
                Span::styled(
                    "tfscope",
                    Style::default()
                        .fg(theme::PANE_FOCUSED_BORDER)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    "  TERRAFORM / OPENTOFU IMPACT EXPLORER",
                    Style::default()
                        .fg(theme::ACTION_REPLACE)
                        .add_modifier(Modifier::BOLD),
                ),
            ]),
            metadata_line("Target:   ", target),
            metadata_line("Selected: ", selected),
            metadata_line("Blast radius: ", format!("{affected} affected resources")),
            Line::from(Span::styled(
                self.app.summary_header(),
                Style::default().fg(theme::PANE_INACTIVE_BORDER),
            )),
        ];
        let text_area = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1),
                Constraint::Min(0),
                Constraint::Length(1),
            ])
            .split(columns[2])[1];
        Paragraph::new(lines).render(text_area, buf);
    }
}

fn metadata_line(label: &'static str, value: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(label, Style::default().fg(theme::PANE_INACTIVE_BORDER)),
        Span::styled(value, Style::default().fg(theme::PANE_FOCUSED_BORDER)),
    ])
}

fn magnifier_pixels() -> [[Option<Color>; ART_WIDTH]; ART_HEIGHT] {
    std::array::from_fn(|y| std::array::from_fn(|x| pixel_at(x, y)))
}

fn pixel_at(x: usize, y: usize) -> Option<Color> {
    let dx = x as isize - 4;
    let dy = y as isize - 4;
    let distance_squared = dx * dx + dy * dy;

    if x >= 6 && y >= 6 && (y as isize - x as isize).abs() <= 1 && distance_squared > 9 {
        return Some(if x == y { PURPLE_HIGHLIGHT } else { PURPLE });
    }

    if distance_squared > 16 {
        return None;
    }
    if distance_squared > 9 {
        return Some(SILVER);
    }
    if (x, y) == (2, 2) || (x, y) == (3, 3) {
        return Some(GLINT);
    }
    if (x, y) == (5, 4) {
        return Some(SPARK);
    }
    Some(CYAN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn magnifier_grid_is_nine_by_nine_and_uses_transparent_palette_pixels() {
        let pixels = magnifier_pixels();

        assert_eq!(pixels.len(), 9);
        assert!(pixels.iter().all(|row| row.len() == 9));
        assert_eq!(pixels[0][0], None);
        for color in [SILVER, CYAN, GLINT, SPARK, PURPLE, PURPLE_HIGHLIGHT] {
            assert!(pixels.iter().flatten().any(|pixel| *pixel == Some(color)));
        }
    }
}
