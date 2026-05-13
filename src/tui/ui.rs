use ratatui::{
    layout::{Constraint, Direction, Layout, Margin, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

use crate::message::Role;

use super::app::{App, SPINNER_FRAMES};

pub fn draw(frame: &mut Frame, app: &App) {
    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(1),
            Constraint::Length(5),
            Constraint::Length(1),
        ])
        .split(frame.area());

    let main = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Min(40), Constraint::Length(30)])
        .split(outer[0]);

    draw_chat(frame, main[0], app);
    draw_sidebar(frame, main[1], app);
    draw_input(frame, outer[1], app);
    draw_status(frame, outer[2], app);

    if app.pending_confirmation.is_some() {
        draw_confirmation(frame, app);
    }
}

fn draw_chat(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    let mut visible_turns = 0;

    for msg in app.conversation.messages() {
        match msg.role {
            Role::System => continue,
            Role::User => {
                visible_turns += 1;
                lines.push(Line::from(Span::styled(
                    "you",
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                )));
                for content_line in msg.content.lines() {
                    lines.push(Line::from(format!("  {content_line}")));
                }
                lines.push(Line::from(""));
            }
            Role::Assistant => {
                visible_turns += 1;
                lines.push(Line::from(Span::styled(
                    "zeroth",
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                )));
                if !msg.content.is_empty() {
                    for content_line in msg.content.lines() {
                        lines.push(Line::from(format!("  {content_line}")));
                    }
                }
                for call in &msg.tool_calls {
                    lines.extend(render_tool_call(call));
                }
                lines.push(Line::from(""));
            }
            Role::Tool => {
                lines.extend(render_tool_result(&msg.content));
                lines.push(Line::from(""));
            }
        }
    }

    if let Some(stream) = &app.current_stream {
        visible_turns += 1;
        let spinner = SPINNER_FRAMES[(app.spinner_tick as usize) % SPINNER_FRAMES.len()];
        lines.push(Line::from(vec![
            Span::styled(
                "zeroth ",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(spinner.to_string(), Style::default().fg(Color::DarkGray)),
        ]));
        for content_line in stream.lines() {
            lines.push(Line::from(format!("  {content_line}")));
        }
        if stream.is_empty() {
            lines.push(Line::from("  "));
        }
        lines.push(Line::from(""));
    } else if app.in_flight {
        let spinner = SPINNER_FRAMES[(app.spinner_tick as usize) % SPINNER_FRAMES.len()];
        lines.push(Line::from(vec![
            Span::styled(
                "zeroth ",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("{spinner} thinking…"),
                Style::default().fg(Color::DarkGray),
            ),
        ]));
        lines.push(Line::from(""));
    }

    if visible_turns == 0 && !app.in_flight {
        lines = vec![Line::from(Span::styled(
            "  no messages yet — type below to begin",
            Style::default().fg(Color::DarkGray),
        ))];
    }

    let inner_height = area.height.saturating_sub(2) as usize;
    let total = lines.len();
    let scroll = total.saturating_sub(inner_height) as u16;

    let para = Paragraph::new(lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(Span::styled(
                    " chat ",
                    Style::default().add_modifier(Modifier::BOLD),
                )),
        )
        .wrap(Wrap { trim: false })
        .scroll((scroll, 0));
    frame.render_widget(para, area);
}

fn render_tool_call(call: &crate::message::ToolCall) -> Vec<Line<'static>> {
    let args = serde_json::to_string(&call.arguments).unwrap_or_default();
    let preview: String = args.chars().take(80).collect();
    let suffix = if args.chars().count() > 80 { " …" } else { "" };
    vec![Line::from(vec![
        Span::styled("  → ", Style::default().fg(Color::Yellow)),
        Span::styled(
            call.name.clone(),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" {preview}{suffix}"),
            Style::default().fg(Color::DarkGray),
        ),
    ])]
}

fn render_tool_result(content: &str) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    lines.push(Line::from(Span::styled(
        "  ↩",
        Style::default().fg(Color::DarkGray),
    )));
    let max_lines = 8;
    let mut shown = 0;
    let total_lines = content.lines().count();
    for line in content.lines().take(max_lines) {
        let truncated: String = line.chars().take(140).collect();
        let suffix = if line.chars().count() > 140 { " …" } else { "" };
        lines.push(Line::from(Span::styled(
            format!("  {truncated}{suffix}"),
            Style::default().fg(Color::DarkGray),
        )));
        shown += 1;
    }
    if total_lines > shown {
        lines.push(Line::from(Span::styled(
            format!("  … ({} more lines)", total_lines - shown),
            Style::default().fg(Color::DarkGray),
        )));
    }
    lines
}

fn draw_sidebar(frame: &mut Frame, area: Rect, app: &App) {
    let mut lines: Vec<Line> = Vec::new();
    if app.sessions_cache.is_empty() {
        lines.push(Line::from(Span::styled(
            "(no sessions yet)",
            Style::default().fg(Color::DarkGray),
        )));
    } else {
        for s in &app.sessions_cache {
            let active = s.id == app.session.id;
            let marker = if active { "▸ " } else { "  " };
            let id_style = if active {
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
            };
            lines.push(Line::from(vec![
                Span::styled(marker, Style::default().fg(Color::Cyan)),
                Span::styled(s.id.clone(), id_style),
            ]));
            let preview: String = s.preview.chars().take(26).collect();
            let suffix = if s.preview.chars().count() > 26 { "…" } else { "" };
            lines.push(Line::from(Span::styled(
                format!("    {} msgs · {preview}{suffix}", s.message_count),
                Style::default().fg(Color::DarkGray),
            )));
        }
    }

    let para = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(Span::styled(
                " sessions ",
                Style::default().add_modifier(Modifier::BOLD),
            )),
    );
    frame.render_widget(para, area);
}

fn draw_input(frame: &mut Frame, area: Rect, app: &App) {
    let title = if app.in_flight {
        " message (waiting…) "
    } else {
        " message "
    };
    let block = Block::default()
        .borders(Borders::ALL)
        .title(Span::styled(title, Style::default().add_modifier(Modifier::BOLD)));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    frame.render_widget(&app.input, inner);
}

fn draw_status(frame: &mut Frame, area: Rect, app: &App) {
    let tools = if app.tools_enabled { "tools on" } else { "tools off" };
    let msg_count = app
        .conversation
        .messages()
        .iter()
        .filter(|m| !matches!(m.role, Role::System))
        .count();

    let mut spans = vec![
        Span::styled(" zeroth ", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw("· "),
        Span::raw(app.provider_name.clone()),
        Span::raw("/"),
        Span::raw(app.current_model.clone()),
        Span::raw(" · "),
        Span::raw(tools),
        Span::raw(" · "),
        Span::raw(format!("{msg_count} msgs")),
        Span::raw(" · "),
        Span::raw(app.session.id.clone()),
    ];

    if app.in_flight {
        let spinner = SPINNER_FRAMES[(app.spinner_tick as usize) % SPINNER_FRAMES.len()];
        spans.push(Span::raw(" · "));
        spans.push(Span::styled(
            spinner.to_string(),
            Style::default().fg(Color::Yellow),
        ));
    }

    if let Some(extra) = &app.status_message {
        spans.push(Span::raw(" · "));
        spans.push(Span::styled(
            extra.clone(),
            Style::default().fg(Color::Yellow),
        ));
    }

    let para = Paragraph::new(Line::from(spans))
        .style(Style::default().bg(Color::DarkGray).fg(Color::White));
    frame.render_widget(para, area);
}

fn draw_confirmation(frame: &mut Frame, app: &App) {
    let pc = match &app.pending_confirmation {
        Some(p) => p,
        None => return,
    };

    let area = frame.area();
    let width = (area.width as f32 * 0.6).clamp(40.0, 80.0) as u16;
    let height = 9u16;
    let x = area.x + (area.width.saturating_sub(width)) / 2;
    let y = area.y + (area.height.saturating_sub(height)) / 2;
    let popup = Rect::new(x, y, width, height);

    frame.render_widget(Clear, popup);

    let block = Block::default()
        .borders(Borders::ALL)
        .title(Span::styled(
            " confirm tool call ",
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ))
        .style(Style::default().bg(Color::Black));
    frame.render_widget(block.clone(), popup);

    let inner = popup.inner(Margin {
        horizontal: 2,
        vertical: 1,
    });
    let args = serde_json::to_string_pretty(&pc.call.arguments).unwrap_or_default();
    let args_preview: String = args.chars().take(200).collect();

    let body = vec![
        Line::from(vec![
            Span::styled(
                "tool: ",
                Style::default().fg(Color::DarkGray),
            ),
            Span::styled(
                pc.call.name.clone(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(args_preview),
        Line::from(""),
        Line::from(vec![
            Span::raw("press "),
            Span::styled(
                "y",
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" to run, "),
            Span::styled(
                "n",
                Style::default()
                    .fg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" / "),
            Span::styled(
                "esc",
                Style::default()
                    .fg(Color::Red)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" to decline"),
        ]),
    ];
    let para = Paragraph::new(body).wrap(Wrap { trim: false });
    frame.render_widget(para, inner);
}
