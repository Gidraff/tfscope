mod app;
mod components;
mod ui;

use crate::graph::DependencyGraph;
use color_eyre::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyModifiers},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;
use std::time::Duration;

pub fn run(graph: DependencyGraph, source_name: String) -> Result<()> {
    enable_raw_mode()?;
    let terminal = match Terminal::new(CrosstermBackend::new(io::stdout())) {
        Ok(terminal) => terminal,
        Err(error) => {
            disable_raw_mode()?;
            return Err(error.into());
        }
    };
    let mut session = TerminalSession {
        terminal,
        restored: false,
    };
    if let Err(error) = execute!(
        session.terminal.backend_mut(),
        EnterAlternateScreen,
        crossterm::cursor::Hide
    ) {
        session.restore()?;
        return Err(error.into());
    }

    let result = run_app(&mut session.terminal, app::App::new(graph, source_name));
    let restore_result = session.restore();
    result?;
    restore_result
}

struct TerminalSession {
    terminal: Terminal<CrosstermBackend<io::Stdout>>,
    restored: bool,
}

impl TerminalSession {
    fn restore(&mut self) -> Result<()> {
        if self.restored {
            return Ok(());
        }

        let screen_result = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let cursor_result = self.terminal.show_cursor();
        let raw_mode_result = disable_raw_mode();
        self.restored = true;
        screen_result?;
        cursor_result?;
        raw_mode_result?;
        Ok(())
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if !self.restored {
            let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
            let _ = self.terminal.show_cursor();
            let _ = disable_raw_mode();
            self.restored = true;
        }
    }
}

fn run_app(terminal: &mut Terminal<CrosstermBackend<io::Stdout>>, mut app: app::App) -> Result<()> {
    loop {
        terminal.draw(|frame| ui::draw(frame, &mut app))?;

        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                if app.search_active {
                    match key.code {
                        KeyCode::Esc => app.cancel_search(),
                        KeyCode::Enter => app.finish_search(),
                        KeyCode::Backspace => app.backspace_search(),
                        KeyCode::Char(character) => app.append_search_char(character),
                        _ => {}
                    }
                    continue;
                }

                match key.code {
                    KeyCode::Char('q') => return Ok(()),
                    KeyCode::Esc if app.has_action_filters() || !app.search_query.is_empty() => {
                        app.reset_all_filters()
                    }
                    KeyCode::Esc => return Ok(()),
                    KeyCode::Char('/') => app.begin_search(),
                    KeyCode::Char('0') => app.reset_all_filters(),
                    KeyCode::Char('1') => app.toggle_action_filter(0),
                    KeyCode::Char('2') => app.toggle_action_filter(1),
                    KeyCode::Char('3') => app.toggle_action_filter(2),
                    KeyCode::Char('4') => app.toggle_action_filter(3),
                    KeyCode::Char('e') => app.export_impact_report()?,
                    KeyCode::Tab | KeyCode::Char('l') => app.focus_next(),
                    KeyCode::BackTab | KeyCode::Char('h') => app.focus_previous(),
                    KeyCode::Enter if app.focused_pane == app::FocusPane::BlastRadius => {
                        app.jump_to_selected_blast()
                    }
                    KeyCode::Down | KeyCode::Char('j') => match app.focused_pane {
                        app::FocusPane::Resources => app.select_next(),
                        app::FocusPane::BlastRadius => app.select_blast_next(),
                        app::FocusPane::Diff => {}
                    },
                    KeyCode::Up | KeyCode::Char('k') => match app.focused_pane {
                        app::FocusPane::Resources => app.select_previous(),
                        app::FocusPane::BlastRadius => app.select_blast_previous(),
                        app::FocusPane::Diff => {}
                    },
                    KeyCode::Home if app.focused_pane == app::FocusPane::Resources => {
                        app.select_first()
                    }
                    KeyCode::End if app.focused_pane == app::FocusPane::Resources => {
                        app.select_last()
                    }
                    KeyCode::Char('d') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        app.scroll_diff_down(10)
                    }
                    KeyCode::Char('d') => app.toggle_simulated_taint(),
                    KeyCode::Char('D') => app.clear_simulated_taints(),
                    KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        app.scroll_diff_up(10)
                    }
                    KeyCode::Char('J') => app.scroll_diff_down(1),
                    KeyCode::Char('K') => app.scroll_diff_up(1),
                    KeyCode::Char('s') => app.toggle_secrets(),
                    _ => {}
                }
            }
        }
    }
}
