use super::*;
use jiff::{ToSpan, civil::Date};
pub(super) struct Chart {
    days: i32,
    back: i32,
    changed_at: Option<f64>,
}
impl Default for Chart {
    fn default() -> Self {
        Self { days: 14, back: 0, changed_at: None }
    }
}

fn duration(s: u64) -> String {
    match s {
        0 => "0m".into(),
        1..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        _ => format!("{}h {:02}m", s / 3600, s / 60 % 60),
    }
}
fn date_str(date: Date) -> String {
    date.strftime("%b %-d").to_string()
}

fn segment(ui: &Ui, r: Rect, key: &str, active: bool, enabled: bool) -> bool {
    let pal = palette(ui);
    let response = ui.interact(r, ui.id().with(key), if enabled { Sense::click() } else { Sense::hover() });
    let hover = transition(ui.ctx(),response.id, response.hovered() && enabled, 0.12);
    let p = ui.painter();
    p.rect_filled(r, 5., if active { pal.primary } else { pal.accent.gamma_multiply(hover * 0.095) });
    let col = if !enabled {
        blend(pal.sub, pal.field, 0.45)
    } else if active {
        pal.on_primary
    } else {
        blend(pal.sub, pal.ink, hover)
    };
    if response.has_focus() {
        p.rect_stroke(r, 6., Stroke::new(1_f32, pal.accent));
    }
    if key == "previous" || key == "next" {
        let d = if key == "previous" { 1. } else { -1. };
        p.add(Shape::line(
            vec![
                r.center() + vec2(2.5 * d, -5.),
                r.center() - vec2(2.5 * d, 0.),
                r.center() + vec2(2.5 * d, 5.),
            ],
            Stroke::new(1.7_f32, col),
        ));
    } else {
        p.text(r.center() - vec2(0., 1.), Align2::CENTER_CENTER, key, font(13.), col);
    }
    let response = match key {
        "previous" => response.on_hover_text("Previous period"),
        "next" => response.on_hover_text("Next period"),
        "Today" => response.on_hover_text("Return to the latest period"),
        _ => response,
    };
    enabled && response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

const RANGES: [i32; 4] = [7, 14, 30, 90];

fn period(stats: &history::Summary, end: Date, days: i32) -> Vec<(Date, u64)> {
    (0..days)
        .rev()
        .map(|offset| {
            let date = end.saturating_sub(offset.days());
            (date, stats.daily.get(&date).copied().unwrap_or_default())
        })
        .collect()
}

// Prefer time intervals that can be read at a glance. Every gridline must have
// a distinct label even for sessions shorter than a minute.
fn tick_step(peak: u64) -> u64 {
    [1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 5400, 7200, 10800, 14400, 21600]
        .into_iter()
        .find(|step| step * 4 >= peak)
        .unwrap_or_else(|| peak.div_ceil(14400) * 3600)
}

fn tick_label(seconds: u64) -> String {
    if seconds > 0 && seconds % 3600 == 0 {
        format!("{}h", seconds / 3600)
    } else if seconds < 3600 && seconds % 60 != 0 && seconds >= 60 {
        format!("{}m {}s", seconds / 60, seconds % 60)
    } else {
        duration(seconds)
    }
}

fn section_info(
    p: &Painter,
    mut x: f32,
    y: f32,
    label: &str,
    value: &str,
    pal: &theme::Palette,
    size: f32,
    room: f32,
) {
    let width = p.layout_no_wrap(label.into(), medium(size), pal.sub).size().x
        + p.layout_no_wrap(value.into(), semibold(size), pal.ink).size().x;
    let size = size * ((room - 8.) / width).min(1.);
    x = p.text(pos2(x, y), Align2::LEFT_CENTER, label, medium(size), pal.sub).right() + 8.;
    p.text(pos2(x, y), Align2::LEFT_CENTER, value, semibold(size), pal.ink);
}

impl Chart {
    pub(super) fn preview_range(&mut self, days: i32) {
        self.days = days;
        self.back = 0;
    }

    pub fn show(&mut self, ui: &mut Ui, history: &history::History, phase: f32, animate: bool) {
        let pal = palette(ui);
        let (today, stats) = history.snapshot();
        let area = ui.available_rect_before_wrap();
        let w = area.width();
        let compact = area.height() < 475.;
        let small = w < 940.;
        let gap = if compact { 10. } else { 16. };
        let pad = if small { 16. } else { 24. };
        let (current, best) = stats.streaks(today);
        let p = ui.painter().clone();

        // Lifetime totals and streaks stay fixed while browsing a different period.
        let top = area.top() + 9.;
        text(&p, pos2(area.left(), top), "All time", 15., pal.ink);
        let mut right = area.right();
        for (label, value) in [
            ("Best streak", format!("{best}d")),
            ("Current streak", format!("{current}d")),
            ("Days played", stats.daily.len().to_string()),
        ] {
            let at = p.text(pos2(right, top), Align2::RIGHT_CENTER, value, semibold(13.5), pal.ink);
            let name = p.text(pos2(at.left() - 7., top), Align2::RIGHT_CENTER, label, medium(13.), pal.sub);
            right = name.left() - 24.;
        }
        let card_y = top + if compact { 19. } else { 25. };
        let card_h = (area.height() * 0.154).clamp(74., 115.);
        let col = (w - 3. * gap) / 4.;
        let metrics = [
            ("Total playtime", duration(stats.total), "Clock"),
            ("Sessions", stats.sessions.to_string(), "Statistics"),
            (
                "Average session",
                duration(stats.total.checked_div(stats.sessions).unwrap_or_default()),
                "Trend",
            ),
            ("Longest session", duration(stats.longest), "Star"),
        ];
        for (i, (label, value, icon)) in metrics.into_iter().enumerate() {
            let r = box_at(area.left() + i as f32 * (col + gap), card_y, col, card_h);
            let inset = if small { 13. } else { 20. };
            let primary = i == 0;
            let surface = if primary { blend(pal.panel, pal.selected, 0.65) } else { pal.panel };
            p.rect_filled(r, 14., surface);
            p.rect_stroke(
                r,
                14.,
                Stroke::new(1_f32, if primary { blend(pal.line, pal.accent, 0.35) } else { pal.line }),
            );
            let y = r.top() + card_h * 0.30;
            let icon_size = if small { 15. } else { 18. };
            glyph(&p, icon, pos2(r.right() - inset - icon_size * 0.5, y), icon_size, pal.accent);
            sub(&p, pos2(r.left() + inset, y), label, if small { 12.5 } else { 14.5 }, pal.sub);
            let mut size = (card_h * 0.30).clamp(22., 32.);
            size *= ((col - 2. * inset)
                / p.layout_no_wrap(value.clone(), semibold(size), pal.ink).size().x)
                .min(1.);
            text(
                &p,
                pos2(r.left() + inset, r.top() + card_h * 0.67),
                &value,
                size,
                if primary { pal.accent } else { pal.ink },
            );
        }
        let chart_y = card_y + card_h + gap;
        let r = Rect::from_min_max(
            pos2(area.left(), chart_y),
            area.right_bottom() - vec2(0., if compact { 22. } else { 30. }),
        );
        p.rect_filled(r, 16., pal.panel);
        p.rect_stroke(r, 16., Stroke::new(1_f32, pal.line));
        let header_y = r.top() + if compact { 31. } else { 42. };
        let prev = (self.days, self.back);
        let controls = box_at(r.right() - pad - 338., header_y - 19., 338., 38.);
        let ranges = box_at(controls.left(), controls.top(), 196., 38.);
        let paging = box_at(controls.right() - 130., controls.top(), 130., 38.);
        for group in [ranges, paging] {
            p.rect_filled(group, 10., pal.field);
            p.rect_stroke(group, 10., Stroke::new(1_f32, pal.line));
        }
        for (i, days) in RANGES.into_iter().enumerate() {
            let b = box_at(ranges.left() + 4. + i as f32 * 47., ranges.top() + 4., 47., 30.);
            if segment(ui, b, &format!("{days}D"), self.days == days, true) {
                self.days = days;
                self.back = 0;
            }
        }
        let oldest = stats.daily.keys().next().copied().unwrap_or(today);
        let first = today.saturating_sub((self.back + self.days - 1).days());
        let x = paging.left() + 4.;
        let y = paging.top() + 4.;
        if segment(ui, box_at(x, y, 30., 30.), "previous", false, oldest < first) {
            self.back += self.days;
        }
        if segment(ui, box_at(x + 30., y, 62., 30.), "Today", false, self.back > 0) {
            self.back = 0;
        }
        if segment(ui, box_at(x + 92., y, 30., 30.), "next", false, self.back > 0) {
            self.back = (self.back - self.days).max(0);
        }
        let now = ui.input(|i| i.time);
        if prev != (self.days, self.back) {
            ui.ctx().request_repaint();
            self.changed_at = Some(now);
        }
        let transition = if animate {
            self.changed_at.map_or(1., |start| ((now - start) / 0.22).clamp(0., 1.) as f32)
        } else {
            1.
        };
        if transition < 1. {
            ui.ctx().request_repaint();
        }
        let end = today.saturating_sub(self.back.days());
        let data = period(&stats, end, self.days);
        let total: u64 = data.iter().map(|(_, n)| n).sum();
        let active = data.iter().filter(|(_, n)| *n > 0).count();
        let (peak_date, peak) = data.iter().copied().max_by_key(|(_, n)| *n).unwrap_or((end, 0));
        let start = data[0].0;
        let first = if start.year() == end.year() {
            date_str(start)
        } else {
            start.strftime("%b %-d, %Y").to_string()
        };
        let dates = format!("{first} – {}", end.strftime("%b %-d, %Y"));
        text(
            &p,
            pos2(r.left() + pad, header_y - 11.),
            "Daily playtime",
            if compact { 16. } else { 19. },
            pal.ink,
        );
        sub(&p, pos2(r.left() + pad, header_y + 13.), &dates, 13.5, pal.sub);

        let summary_h = if compact { 41. } else { 60. };
        let summary_y = r.bottom() - summary_h;
        let plot = Rect::from_min_max(
            pos2(r.left() + pad + 60., header_y + if compact { 38. } else { 52. }),
            pos2(r.right() - pad - 8., summary_y - if compact { 30. } else { 40. }),
        );
        if peak > 0 {
            let step = tick_step(peak);
            for k in 0..=4 {
                let y = plot.bottom() - k as f32 * plot.height() / 4.;
                p.hline(plot.x_range(), y, Stroke::new(1_f32, pal.line));
                p.text(
                    pos2(plot.left() - 12., y),
                    Align2::RIGHT_CENTER,
                    tick_label(k * step),
                    medium(12.),
                    pal.sub,
                );
            }
            let dx = plot.width() / self.days as f32;
            let every = (64. / dx).ceil().max(1.) as usize;
            for (i, (day, seconds)) in data.iter().enumerate() {
                let x = plot.left() + dx * (i as f32 + 0.5);
                let region = box_at(x - dx * 0.5, plot.top(), dx, plot.height());
                let response = ui.interact(region, ui.id().with(("play-day", i)), Sense::hover());
                let hot = response.hovered();
                let hover = if animate {
                    super::transition(ui.ctx(), response.id, hot, 0.12)
                } else {
                    hot as u8 as f32
                };
                if hover > 0.001 {
                    p.rect_filled(
                        region.shrink2(vec2(1., 0.)),
                        6.,
                        pal.accent.gamma_multiply(0.065 * hover),
                    );
                }
                let bw = (dx * 0.56).min(60.);
                let progress = 1. - (1. - phase.min(transition)).powi(3);
                let h = plot.height() * (*seconds as f32 / (step * 4) as f32) * progress;
                let is_today = *day == today;
                let base = if is_today {
                    pal.green
                } else {
                    blend(pal.purple, pal.accent, 0.12 + 0.45 * *seconds as f32 / peak as f32)
                };
                let color = blend(base, pal.ink, hover * 0.25);
                if *seconds > 0 {
                    let h = h.max(3.);
                    let radius = (bw * 0.22).min(6.).min(h * 0.5);
                    let bar = box_at(x - bw * 0.5, plot.bottom() - h, bw, h);
                    p.rect_filled(bar, Rounding { nw: radius, ne: radius, sw: 0., se: 0. }, color);
                } else {
                    p.rect_filled(box_at(x - bw * 0.5, plot.bottom() - 2., bw, 2.), 1., pal.line);
                }
                let last = data.len() - 1;
                if i == last || (i % every == 0 && last - i >= every) {
                    let label = if is_today { "Today".to_owned() } else { date_str(*day) };
                    let align =
                        if i == last && dx < 54. { Align2::RIGHT_CENTER } else { Align2::CENTER_CENTER };
                    p.text(
                        pos2(
                            if align == Align2::RIGHT_CENTER { plot.right() } else { x },
                            plot.bottom() + 17.,
                        ),
                        align,
                        label,
                        medium(12.),
                        if is_today { pal.green } else { pal.sub },
                    );
                }
                response.on_hover_text(format!(
                    "{}  ·  {}",
                    day.strftime("%a, %b %-d"),
                    duration(*seconds)
                ));
            }
        } else {
            let center = plot.center();
            glyph(&p, "Statistics", center - vec2(0., 20.), 21., pal.accent);
            p.text(
                center + vec2(0., 13.),
                Align2::CENTER_CENTER,
                if stats.sessions == 0 {
                    "Launch a game to start tracking playtime."
                } else {
                    "No playtime in this period."
                },
                medium(15.),
                pal.sub,
            );
        }
        p.hline((r.left() + pad)..=(r.right() - pad), summary_y, Stroke::new(1_f32, pal.line));
        let items = [
            ("Playtime", duration(total)),
            ("Active days", format!("{active} / {}", self.days)),
            ("Daily average", duration(total / self.days as u64)),
            (
                "Peak day",
                if peak == 0 {
                    "—".into()
                } else {
                    format!("{} · {}", date_str(peak_date), duration(peak))
                },
            ),
        ];
        let mid = summary_y + summary_h * 0.5;
        let usable = w - 2. * pad;
        let starts = [0., 0.23, 0.45, 0.70];
        for (i, (label, value)) in items.iter().enumerate() {
            let x = r.left() + pad + starts[i] * usable;
            if i > 0 {
                p.vline(
                    x - if small { 9. } else { 16. },
                    mid - 8. ..=mid + 8.,
                    Stroke::new(1_f32, pal.line),
                );
            }
            let end = starts.get(i + 1).map_or(1., |v| *v);
            let room = usable * (end - starts[i])
                - if i == 3 {
                    0.
                } else if small {
                    16.
                } else {
                    26.
                };
            section_info(&p, x, mid, label, value, &pal, if small { 12. } else { 14. }, room);
        }
        sub(
            &p,
            pos2(r.left(), (r.bottom() + area.bottom()) * 0.5 + 3.),
            "Playtime is recorded while the launcher is open.",
            12.,
            pal.sub,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periods_cover_full_calendar_days_and_exclude_outside_records() {
        let end: Date = "2026-01-03".parse().unwrap();
        let mut stats = history::Summary::default();
        for (offset, seconds) in [(0, 60), (6, 90), (7, 120), (13, 30), (90, 60)] {
            stats.daily.insert(end.saturating_sub(offset.days()), seconds);
        }
        for (days, expected) in [(7, 150), (14, 300), (30, 300), (90, 300)] {
            let data = period(&stats, end, days);
            assert_eq!(data.len(), days as usize);
            assert_eq!(data.last(), Some(&(end, 60)));
            assert_eq!(data[days as usize - 2].1, 0);
            assert_eq!(data.iter().map(|(_, n)| n).sum::<u64>(), expected);
        }
        let earlier = period(&stats, end.saturating_sub(7.days()), 7);
        assert_eq!(earlier.last().unwrap().1, 120);
    }

    #[test]
    fn chart_ticks_are_distinct_and_cover_the_peak() {
        for peak in [1, 58, 60, 90, 239, 3600, 15180, 86400, 172801] {
            let step = tick_step(peak);
            assert!(4 * step >= peak);
            let labels: std::collections::BTreeSet<_> = (0..=4).map(|i| tick_label(i * step)).collect();
            assert_eq!(labels.len(), 5);
        }
    }
}
