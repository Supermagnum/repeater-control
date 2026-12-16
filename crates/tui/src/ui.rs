//! Layout and widgets for the repeater TUI.

use crate::app::{App, MenuItem};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Sparkline, Wrap};
use ratatui::Frame;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let _ = app.ascii; // reserved for future glyph variants; borders stay ASCII-safe

    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(8),
            Constraint::Length(7),
            Constraint::Length(1),
        ])
        .split(frame.area());

    let top = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Length(22), Constraint::Min(40)])
        .split(root[0]);

    draw_menu(frame, app, top[0]);
    draw_detail(frame, app, top[1]);
    draw_event_log(frame, app, root[1]);
    draw_footer(frame, app, root[2]);

    if app.confirm.is_some() {
        draw_confirm(frame, app);
    }
}

fn title_style() -> Style {
    Style::default()
        .fg(Color::Cyan)
        .add_modifier(Modifier::BOLD)
}

fn draw_menu(frame: &mut Frame, app: &mut App, area: Rect) {
    let items: Vec<ListItem> = MenuItem::ALL
        .iter()
        .map(|m| ListItem::new(m.label()))
        .collect();
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(Span::styled(" Menu ", title_style())),
        )
        .highlight_style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, area, &mut app.menu);
}

fn draw_detail(frame: &mut Frame, app: &App, area: Rect) {
    let title = format!(" {} ", app.selected_menu().label());
    let block = Block::default()
        .borders(Borders::ALL)
        .title(Span::styled(title, title_style()));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    match app.selected_menu() {
        MenuItem::Modules => draw_modules(frame, app, inner),
        MenuItem::Frequencies => draw_frequencies(frame, app, inner),
        MenuItem::Users => draw_users(frame, app, inner),
        MenuItem::Logs => draw_logs_pane(frame, app, inner),
        MenuItem::TimeGnss => draw_time(frame, app, inner),
        MenuItem::System => draw_system(frame, app, inner),
    }
}

fn draw_modules(frame: &mut Frame, app: &App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(4), Constraint::Length(4)])
        .split(area);

    let mut lines = Vec::new();
    if app.snapshot.modules.is_empty() {
        lines.push(Line::from("no modules"));
    }
    for m in &app.snapshot.modules {
        let tx = if m.tx_shutdown {
            "SHUTDOWN"
        } else if m.tx_enabled {
            "TX on"
        } else {
            "TX off"
        };
        lines.push(Line::from(format!(
            "M{}  {:>4.1} W  PA {:>5.1} C  SWR {:>4.2}  {}  mode={}",
            m.id, m.power_w, m.pa_temp_c, m.swr, tx, m.mode
        )));
        lines.push(Line::from(format!(
            "     fwd={:.2} W  refl={:.2} W",
            m.forward_power_w, m.reflected_power_w
        )));
    }
    let actions = app.actions_for_menu();
    if !actions.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Actions (Tab / Enter):",
            Style::default().fg(Color::Yellow),
        )));
        for (i, a) in actions.iter().enumerate() {
            let mark = if i == app.action_idx { "*" } else { " " };
            lines.push(Line::from(format!("{mark} {i}. {}", a.label)));
        }
    }
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), chunks[0]);

    let spark_data: Vec<u64> = app
        .snapshot
        .swr_history
        .iter()
        .map(|v| ((v - 1.0) * 100.0).max(0.0) as u64)
        .collect();
    let spark = Sparkline::default()
        .block(
            Block::default()
                .borders(Borders::TOP)
                .title(" SWR (recent) "),
        )
        .data(&spark_data)
        .style(Style::default().fg(Color::Green));
    frame.render_widget(spark, chunks[1]);
}

fn draw_frequencies(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines = Vec::new();
    for m in &app.snapshot.modules {
        let (rx, tx, name) = match &m.flowgraph {
            Some(fg) => (
                fg.rx_freq_mhz
                    .map(|f| format!("{f:.3} MHz"))
                    .unwrap_or_else(|| "-".into()),
                fg.tx_freq_mhz
                    .map(|f| format!("{f:.3} MHz"))
                    .unwrap_or_else(|| "-".into()),
                fg.file_name.clone(),
            ),
            None => ("-".into(), "-".into(), "(none)".into()),
        };
        lines.push(Line::from(format!(
            "Module {}  {}  mode={}",
            m.id, name, m.mode
        )));
        lines.push(Line::from(format!("  RX {rx}   TX {tx}")));
    }
    if lines.is_empty() {
        lines.push(Line::from("no flowgraphs loaded"));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_users(frame: &mut Frame, app: &App, area: Rect) {
    let mut lines = vec![Line::from(Span::styled(
        "Known users",
        Style::default().add_modifier(Modifier::BOLD),
    ))];
    for u in &app.snapshot.users {
        let active = app
            .snapshot
            .sessions
            .iter()
            .filter(|s| s.callsign == u.callsign)
            .count();
        lines.push(Line::from(format!(
            "  {} ({})  active_sessions={}",
            u.callsign, u.role, active
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Active sessions",
        Style::default().add_modifier(Modifier::BOLD),
    )));
    if app.snapshot.sessions.is_empty() {
        lines.push(Line::from("  (none)"));
    }
    for s in &app.snapshot.sessions {
        lines.push(Line::from(format!("  {} ({})", s.callsign, s.role)));
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_logs_pane(frame: &mut Frame, app: &App, area: Rect) {
    let lines: Vec<Line> = app
        .snapshot
        .logs
        .iter()
        .rev()
        .take(area.height as usize)
        .map(|e| Line::from(format!("[{}] {}: {}", e.unix_secs, e.level, e.message)))
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_time(frame: &mut Frame, app: &App, area: Rect) {
    let gnss = match app.snapshot.gnss_available {
        Some(true) => "lock / available",
        Some(false) => "no lock",
        None => "unknown",
    };
    let ntp = match app.snapshot.timeserver_available {
        Some(true) => "available",
        Some(false) => "unavailable",
        None => "unknown",
    };
    let mut lines = vec![
        Line::from(format!("Active time source: {}", app.snapshot.time_source)),
        Line::from(format!("GNSS:               {gnss}")),
        Line::from(format!("Timeserver (NTP):   {ntp}")),
        Line::from(""),
        Line::from("Fallback: GNSS -> remote GNSS -> timeserver"),
    ];
    let actions = app.actions_for_menu();
    if !actions.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Actions (Tab / Enter):",
            Style::default().fg(Color::Yellow),
        )));
        for (i, a) in actions.iter().enumerate() {
            let mark = if i == app.action_idx { "*" } else { " " };
            lines.push(Line::from(format!("{mark} {i}. {}", a.label)));
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_system(frame: &mut Frame, app: &App, area: Rect) {
    let b = &app.snapshot.battery;
    let mut lines = vec![
        Line::from(format!(
            "Link: {}",
            if app.snapshot.connected {
                "connected"
            } else {
                "disconnected"
            }
        )),
        Line::from(format!(
            "Battery: {:.2} V  {:.2} A  {}  remaining={:.1}%",
            b.battery_v, b.battery_i, b.state, b.capacity_remaining_pct
        )),
        Line::from(format!(
            "  batt_temp={:.1} C  internal={:.1} C  AC_fail={}  usable_ah={:.1}",
            b.temperature_c, b.internal_temp_c, b.ac_fail, b.usable_ah
        )),
        Line::from(format!(
            "PSU: in={:.0} V  out={:.1} V / {:.2} A",
            b.input_v, b.output_v, b.output_i
        )),
        Line::from(format!("Status: {}", app.status_line)),
    ];
    let actions = app.actions_for_menu();
    if !actions.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Actions (Tab / Enter):",
            Style::default().fg(Color::Yellow),
        )));
        for (i, a) in actions.iter().enumerate() {
            let mark = if i == app.action_idx { "*" } else { " " };
            lines.push(Line::from(format!("{mark} {i}. {}", a.label)));
        }
    }
    frame.render_widget(Paragraph::new(lines), area);
}

fn draw_event_log(frame: &mut Frame, app: &App, area: Rect) {
    let lines: Vec<Line> = app
        .snapshot
        .logs
        .iter()
        .rev()
        .take(area.height.saturating_sub(2) as usize)
        .map(|e| {
            let style = match e.level.as_str() {
                "ERROR" | "ALARM" => Style::default().fg(Color::Red),
                "WARN" => Style::default().fg(Color::Yellow),
                _ => Style::default(),
            };
            Line::from(Span::styled(
                format!("[{}] {}: {}", e.unix_secs, e.level, e.message),
                style,
            ))
        })
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let para = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(Span::styled(" Event log ", title_style())),
    );
    frame.render_widget(para, area);
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let hints = if app.confirm.is_some() {
        " y confirm   n/Esc cancel "
    } else {
        " Up/Down menu   Tab action   Enter confirm RF   q quit "
    };
    let line = Line::from(vec![
        Span::styled(hints, Style::default().fg(Color::DarkGray)),
        Span::raw("  "),
        Span::styled(&app.status_line, Style::default().fg(Color::Gray)),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn draw_confirm(frame: &mut Frame, app: &App) {
    let Some(action) = &app.confirm else {
        return;
    };
    let area = centered_rect(60, 7, frame.area());
    frame.render_widget(Clear, area);
    let text = vec![
        Line::from(Span::styled(
            "Confirm RF / config change",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(action.label.as_str()),
        Line::from(format!("command: {}", action.command)),
        Line::from(""),
        Line::from("Press y to run, n or Esc to cancel"),
    ];
    let para = Paragraph::new(text).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Yellow))
            .title(" Confirm "),
    );
    frame.render_widget(para, area);
}

fn centered_rect(percent_x: u16, height: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - height.saturating_mul(100) / r.height.max(1)) / 2),
            Constraint::Length(height),
            Constraint::Percentage((100 - height.saturating_mul(100) / r.height.max(1)) / 2),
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
