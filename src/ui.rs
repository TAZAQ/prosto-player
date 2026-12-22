use crate::{
    App, Cmd, Panel,
    plugins::v1::{Element, Message},
    queue::Item,
    video::Aspect,
};
use crate::{locale, tr};
use eframe::egui::*;
use std::time::{Duration, Instant};

const TEXT: Color32 = Color32::WHITE;
const SUB: Color32 = Color32::from_gray(180);
const BG: Color32 = Color32::from_gray(15);
const ACCENT: Color32 = Color32::from_rgb(255, 0, 51);
const PANEL: Color32 = Color32::from_black_alpha(244);
const HOVER: Color32 = Color32::from_gray(28);
const MENU_WIDTH: f32 = 376.;
const VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));

pub fn setup(ctx: &Context, icon: IconData) -> TextureHandle {
    ctx.set_theme(Theme::Dark);
    ctx.style_mut(|style| {
        style.visuals.widgets.hovered.bg_stroke = Stroke::NONE;
        style.visuals.widgets.hovered.weak_bg_fill = Color32::from_white_alpha(26);
        style.visuals.widgets.active.bg_stroke = Stroke::NONE;
        style.visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
        style.visuals.selection.bg_fill = Color32::from_gray(45);
        style.visuals.selection.stroke = Stroke::NONE;
        style.visuals.override_text_color = Some(TEXT);
        style.spacing.button_padding = vec2(5., 3.);
    });
    ctx.load_texture(
        "logo",
        ColorImage::from_rgba_unmultiplied([icon.width as usize, icon.height as usize], &icon.rgba),
        TextureOptions::LINEAR,
    )
}

fn rect(center: Pos2, w: f32, h: f32) -> Rect {
    Rect::from_center_size(center, vec2(w, h))
}

fn playback_indicator(ui: &Ui, paused: bool, progress: f32) {
    let screen = ui.max_rect();
    let center = screen.center();
    let radius = (screen.height() * 0.06).clamp(26., 44.) * (1. + 0.24 * progress);
    let opacity = remap_clamp(progress, 0.25..=1., 1.0..=0.0);
    let white = Color32::from_white_alpha((255. * opacity) as u8);
    let painter = ui.painter();
    painter.circle_filled(
        center,
        radius,
        Color32::from_black_alpha((160. * opacity) as u8),
    );
    if paused {
        for side in [-1., 1.] {
            let bar = center + vec2(side * radius * 0.2, 0.);
            painter.rect_filled(rect(bar, radius * 0.2, radius * 0.76), 1, white);
        }
    } else {
        painter.add(Shape::convex_polygon(
            vec![
                center + vec2(-0.25, -0.42) * radius,
                center + vec2(0.47, 0.) * radius,
                center + vec2(-0.25, 0.42) * radius,
            ],
            white,
            Stroke::NONE,
        ));
    }
}

fn button(ui: &mut Ui, pos: Pos2, text: &str, hint: &str, active: bool) -> bool {
    let (font, width) = match text {
        "▶" | "⏸" => (FontId::proportional(26.), 38.),
        "⏮" | "⏭" => (FontId::proportional(21.), 38.),
        "×" | "−" | "□" | "▢" => (FontId::monospace(19.), 34.),
        _ if text.contains('×') => (FontId::proportional(15.), 56.),
        _ => (FontId::proportional(22.), 38.),
    };
    let label = RichText::new(text).font(font).color(TEXT);
    ui.place(
        rect(pos, width, 34.),
        Button::new(label).selected(active).corner_radius(8),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .on_hover_text(hint)
    .clicked()
}

enum Row<'a> {
    Switch(bool),
    Submenu(&'a str),
    Choice(bool),
    Back,
}

fn menu_row(ui: &mut Ui, glyph: &str, label: &str, end: Row<'_>) -> Response {
    let height = match end {
        Row::Switch(_) | Row::Submenu(_) => ui.max_rect().height() / 6.,
        Row::Choice(_) | Row::Back => 48.,
    };
    let (r, response) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    if response.hovered() || response.has_focus() || response.is_pointer_button_down_on() {
        p.rect_filled(r, 8, HOVER);
    }
    let left = |x| r.left_center() + vec2(x, 0.);
    let right = |x| r.right_center() - vec2(x, 0.);
    p.text(
        left(22.),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(23.),
        TEXT,
    );
    p.text(
        left(56.),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(14.),
        TEXT,
    );
    match end {
        Row::Switch(on) => {
            response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, on, label));
            let center = right(31.);
            p.rect_filled(
                rect(center, 40., 22.),
                11,
                Color32::from_gray(if on { 100 } else { 52 }),
            );
            p.circle_filled(
                center + vec2(if on { 9. } else { -9. }, 0.),
                10.,
                if on { TEXT } else { SUB },
            );
        }
        Row::Choice(selected) => {
            response.widget_info(|| {
                WidgetInfo::selected(WidgetType::RadioButton, true, selected, label)
            });
            if selected {
                p.text(
                    right(26.),
                    Align2::CENTER_CENTER,
                    "✔",
                    FontId::proportional(20.),
                    TEXT,
                );
            }
        }
        Row::Submenu(value) => {
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, format!("{label} {value}"))
            });
            p.text(
                right(34.),
                Align2::RIGHT_CENTER,
                value,
                FontId::proportional(14.),
                SUB,
            );
            p.text(
                right(18.),
                Align2::CENTER_CENTER,
                "›",
                FontId::proportional(20.),
                SUB,
            );
        }
        Row::Back => {
            response
                .widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, tr("Back", "Назад")));
            p.hline(r.x_range(), r.bottom(), (1., Color32::from_gray(45)));
        }
    }
    response
}

fn speed_label(speed: f64) -> String {
    let label = format!("{speed}×");
    if locale::russian() {
        label.replace('.', ",")
    } else {
        label
    }
}

fn clock(seconds: f64) -> String {
    let t = seconds as u64;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}

fn shade(ui: &Ui, y: f32, height: f32) {
    let mut mesh = Mesh::default();
    for (dy, alpha) in [(0., 205), (height, 0)] {
        for x in [0., ui.max_rect().right()] {
            mesh.colored_vertex(pos2(x, y + dy), Color32::from_black_alpha(alpha));
        }
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    ui.painter().add(mesh);
}

fn slider(
    ui: &mut Ui,
    name: &str,
    r: Rect,
    fraction: f64,
    color: Color32,
) -> (Response, Option<f64>) {
    let resp = ui
        .interact(r, ui.id().with(name), Sense::click_and_drag())
        .on_hover_cursor(CursorIcon::PointingHand);
    let next = if resp.clicked() || resp.dragged() {
        resp.interact_pointer_pos()
            .map(|pos| remap_clamp(pos.x, r.x_range(), 0.0..=1.0) as f64)
    } else {
        None
    };
    let t = next.unwrap_or(fraction).clamp(0., 1.) as f32;
    let x = lerp(r.x_range(), t);
    let hover = resp.hovered() || resp.dragged();
    let track = rect(r.center(), r.width(), if hover { 6. } else { 4. });
    let painter = ui.painter();
    painter.rect_filled(track, 3, Color32::from_white_alpha(60));
    painter.rect_filled(
        Rect::from_min_max(track.min, pos2(x, track.bottom())),
        3,
        color,
    );
    if t > 0. || hover {
        painter.circle_filled(pos2(x, r.center().y), if hover { 7. } else { 5. }, color);
    }
    resp.widget_info(|| WidgetInfo::slider(true, t as f64 * 100., name));
    (resp, next)
}

impl App {
    pub fn draw(&mut self, ui: &mut Ui, visible: bool) {
        let screen = ui.max_rect();
        let ctx = ui.ctx().clone();
        let video = self.player.video_ratio;
        let surface = ui.interact(screen, ui.id().with("screen"), Sense::click());
        if surface.clicked_by(PointerButton::Primary) {
            let closed_panel = self.panel.take().is_some();
            if surface.double_clicked() {
                self.player.pending_toggle = None;
                self.toggle_fullscreen(&ctx);
            } else if !closed_panel && self.player.queue.current.is_some() {
                // Wait out egui's double-click window before touching playback.
                let delay = ctx.options(|o| o.input_options.max_double_click_delay);
                self.player.pending_toggle = Some(Instant::now() + Duration::from_secs_f64(delay));
            }
        }
        if let Some(deadline) = self.player.pending_toggle {
            if let Some(remaining) = deadline.checked_duration_since(Instant::now()) {
                ctx.request_repaint_after(remaining);
            } else {
                self.player.pending_toggle = None;
                self.toggle_play();
            }
        }
        if let Some(ratio) = video {
            self.player.draw_video(ui, ratio);
            if visible {
                shade(ui, 0., 90.);
                shade(ui, screen.bottom(), -140.);
            }
        } else {
            ui.painter().rect_filled(screen, 0, BG);
            self.home(ui);
        }
        if visible {
            self.header(ui);
            self.transport(ui);
            if let Some(start) = self.player.last_toggle {
                let progress = start.elapsed().as_secs_f32() / 0.46;
                if video.is_some() && progress < 1. {
                    playback_indicator(ui, self.player.paused, progress);
                    ctx.request_repaint_after(Duration::from_millis(16));
                } else {
                    self.player.last_toggle = None;
                }
            }
            self.popup(ui);
        }
        if !self.fullscreen && !ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            resize_edges(ui);
        }
        if let Some((msg, time)) = &self.player.toast {
            let ttl = Duration::from_secs(3);
            if time.elapsed() < ttl {
                ctx.request_repaint_after(ttl.saturating_sub(time.elapsed()));
                let r = rect(
                    screen.center_top() + vec2(0., 79.),
                    (screen.width() - 48.).min(480.),
                    36.,
                );
                ui.painter()
                    .rect_filled(r, 10, Color32::from_black_alpha(220));
                ui.place(
                    r.shrink(5.),
                    Label::new(RichText::new(msg).size(14.)).truncate(),
                );
            }
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) {
            ui.painter()
                .rect_filled(screen, 0, Color32::from_black_alpha(200));
            ui.painter()
                .rect_stroke(screen.shrink(14.), 15, (2., ACCENT), StrokeKind::Inside);
            ui.painter().text(
                screen.center(),
                Align2::CENTER_CENTER,
                tr("Add to playlist", "Добавить в плейлист"),
                FontId::proportional(25.),
                TEXT,
            );
        }
    }

    fn home(&mut self, ui: &mut Ui) {
        let mut r = ui.max_rect();
        if self.panel.is_some() && r.width() >= MENU_WIDTH + 440. {
            r.max.x -= MENU_WIDTH + 20.;
        }
        let empty = self.player.queue.items.is_empty();
        let short = r.height() < 370.;
        let c = r.center() - vec2(0., if short { 24. } else { 14. });
        let scale = ((r.height() - 120.) / 300.).clamp(0.55, 1.);
        let logo = c - vec2(0., 66. * scale);
        let size = 108. * scale * self.player.pulse.logo();
        // The bars step aside with the edge of the logo and stay put at the far end.
        let push = (size - 108. * scale) / 2.;
        let painter = ui.painter();
        let width = (r.width() * 0.43).min(402.);
        for i in 0..55 {
            let t = i as f32 / 55.;
            let x = 68. * scale + (width - 68. * scale) * t + push * (1. - t);
            let peak = (t * 16. + 0.7).sin().abs().powf(3.);
            let h = 3.
                + (1. - t).powi(2)
                    * (28. + 50. * peak)
                    * (i as f32 * 2.7 + 0.9).sin().abs()
                    * self.player.pulse.bar(t);
            let color = BG.lerp_to_gamma(ACCENT, (1. - t).powf(1.45) * 0.63);
            for sign in [-1., 1.] {
                painter.rect_filled(rect(logo + vec2(sign * x, 0.), 2.7, h * scale), 2, color);
            }
        }
        painter.image(
            self.logo.id(),
            rect(logo, size, size),
            Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
            Color32::WHITE,
        );
        let text = if empty {
            tr("Drop files here", "Перетащите файлы сюда").into()
        } else {
            self.player.title()
        };
        let title_rect = rect(c + vec2(0., 23. * scale), r.width() - 50., 36.);
        ui.place(
            title_rect,
            Label::new(RichText::new(text).size(20. + 6. * scale)).truncate(),
        );
        let sub = if empty {
            tr(
                "Videos, music, folders and playlists",
                "Видео, аудио, папки и плейлисты",
            )
            .to_owned()
        } else if self.player.finished {
            tr("Playback finished", "Воспроизведение завершено").to_owned()
        } else {
            format!(
                "{} {} {}  ·  {}",
                self.player.queue.current.unwrap_or_default() + 1,
                tr("of", "из"),
                self.player.queue.items.len(),
                clock(self.player.duration)
            )
        };
        if !short || !empty {
            ui.painter().text(
                c + vec2(0., 23. * scale + 30.),
                Align2::CENTER_CENTER,
                sub,
                FontId::proportional(15.),
                SUB,
            );
        }
        if empty {
            let center = c + vec2(0., if short { 62. } else { 69. * scale + 41. });
            let b = rect(center, 230., 48.);
            let response = ui
                .place(b, Button::new("").corner_radius(8).fill(HOVER))
                .on_hover_cursor(CursorIcon::PointingHand);
            let p = ui.painter();
            if response.hovered() {
                p.rect_filled(b, 8, Color32::from_white_alpha(20));
            }
            p.text(
                center - vec2(90., 0.),
                Align2::CENTER_CENTER,
                "📂",
                FontId::proportional(21.),
                TEXT,
            );
            p.text(
                center - vec2(12., 0.),
                Align2::CENTER_CENTER,
                tr("Open files", "Открыть файлы"),
                FontId::proportional(14.),
                TEXT,
            );
            p.text(
                center + vec2(92., 0.),
                Align2::RIGHT_CENTER,
                "Ctrl O",
                FontId::proportional(13.),
                SUB,
            );
            response.widget_info(|| {
                WidgetInfo::labeled(WidgetType::Button, true, tr("Open files", "Открыть файлы"))
            });
            if response.clicked() {
                self.open();
            }
        }
    }

    fn header(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let y = 28.;
        let left = |x| pos2(x, y);
        let right = |x| pos2(r.right() - x, y);
        let occupied = if self.fullscreen { 55. } else { 191. };
        let drag = ui.interact(
            Rect::from_min_max(pos2(0., 4.), pos2(r.width() - occupied, 52.)),
            ui.id().with("title"),
            Sense::click_and_drag(),
        );
        if !self.fullscreen {
            if drag.double_clicked() {
                ctx.send_viewport_cmd(Cmd::Maximized(!maximized));
            } else if drag.drag_started_by(PointerButton::Primary) {
                // The window manager takes the pointer and may consume the release on X11.
                ctx.stop_dragging();
                ctx.send_viewport_cmd(Cmd::StartDrag);
            }
        }
        let title = self.player.title();
        if self.player.queue.current.is_some() {
            if button(
                ui,
                left(32.),
                "📂",
                tr("Open files  ·  Ctrl O", "Открыть файлы  ·  Ctrl O"),
                false,
            ) {
                self.open();
            }
        } else {
            ui.painter().image(
                self.logo.id(),
                rect(left(32.), 24., 24.),
                Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
                Color32::WHITE,
            );
        }
        let area = Rect::from_min_max(pos2(54., 10.), pos2(r.width() - occupied, 46.));
        ui.painter().with_clip_rect(area).text(
            left(54.),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(15.),
            TEXT,
        );
        if button(
            ui,
            right(occupied - 25.),
            "📌",
            tr("Always on top  ·  T", "Поверх всех окон  ·  T"),
            self.pinned,
        ) {
            self.pin(&ctx);
        }
        if !self.fullscreen {
            ui.painter().vline(
                r.width() - 138.,
                19. ..=37.,
                (1., Color32::from_white_alpha(43)),
            );
            if button(ui, right(109.), "−", tr("Minimize", "Свернуть"), false) {
                ctx.send_viewport_cmd(Cmd::Minimized(true));
            }
            if button(
                ui,
                right(68.),
                if maximized { "▢" } else { "□" },
                tr("Maximize / restore", "Размер окна"),
                false,
            ) {
                ctx.send_viewport_cmd(Cmd::Maximized(!maximized));
            }
            if button(ui, right(27.), "×", tr("Close", "Закрыть"), false) {
                ctx.send_viewport_cmd(Cmd::Close);
            }
        }
    }

    fn transport(&mut self, ui: &mut Ui) {
        let r = ui.max_rect();
        let y = r.bottom() - 36.;
        let left = |x| pos2(x, y);
        let right = |x| pos2(r.right() - x, y);
        let compact = r.width() < 710.;
        let p = &mut self.player;
        let time = rect(left(r.width() / 2.) - vec2(0., 35.), r.width() - 48., 22.);
        let (seek, value) = slider(
            ui,
            tr("Seek", "Перемотка"),
            time,
            p.position / p.duration.max(0.01),
            ACCENT,
        );
        if p.duration > 0. {
            if let Some(pos) = seek.hover_pos() {
                let t = remap_clamp(pos.x, time.x_range(), 0.0..=1.0) as f64;
                seek.on_hover_text_at_pointer(clock(t * p.duration));
            }
            if let Some(value) = value {
                p.seek(value * p.duration);
            }
        }
        if button(
            ui,
            left(39.),
            "⏮",
            tr("Previous  ·  P", "Предыдущий  ·  P"),
            false,
        ) {
            p.step(-1);
        }
        let play = button(
            ui,
            left(84.),
            if p.paused { "▶" } else { "⏸" },
            tr(
                "Play / pause  ·  Space",
                "Воспроизведение / пауза  ·  Пробел",
            ),
            false,
        );
        if button(
            ui,
            left(129.),
            "⏭",
            tr("Next  ·  N", "Следующий  ·  N"),
            false,
        ) {
            p.step(1);
        }
        let speaker = if p.muted || p.volume == 0. {
            "🔇"
        } else if p.volume < 45. {
            "🔉"
        } else {
            "🔊"
        };
        if button(
            ui,
            left(181.),
            speaker,
            tr("Mute / unmute  ·  M", "Звук  ·  M"),
            p.muted,
        ) {
            p.mute();
        }
        if !compact {
            let (response, volume) = slider(
                ui,
                tr("Volume", "Громкость"),
                rect(left(248.), 84., 28.),
                if p.muted { 0. } else { p.volume / 100. },
                TEXT,
            );
            response.on_hover_text(format!("{:.0}%", p.volume));
            if let Some(volume) = volume {
                p.set_volume((volume * 100.).round());
            }
        }
        if r.width() >= 600. {
            let x = if compact { 210. } else { 314. };
            let t = ui.painter().text(
                left(x),
                Align2::LEFT_CENTER,
                clock(p.position),
                FontId::proportional(14.),
                TEXT,
            );
            ui.painter().text(
                left(t.right()),
                Align2::LEFT_CENTER,
                format!("  /  {}", clock(p.duration)),
                FontId::proportional(14.),
                SUB,
            );
        }
        if play {
            self.toggle_play();
        }
        let speed = speed_label(self.player.speed);
        if button(
            ui,
            right(190.),
            &speed,
            tr("Playback speed", "Скорость воспроизведения"),
            self.panel == Some(Panel::Speed) || self.player.speed != 1.,
        ) {
            self.toggle_panel(Panel::Speed);
        }
        if button(
            ui,
            right(130.),
            "☰",
            tr("Playlist  ·  L", "Плейлист  ·  L"),
            self.panel == Some(Panel::Queue),
        ) {
            self.toggle_panel(Panel::Queue);
        }
        if button(
            ui,
            right(83.),
            "⚙",
            tr("Settings", "Настройки"),
            matches!(
                self.panel,
                Some(Panel::Settings | Panel::Aspect | Panel::Language | Panel::About)
            ),
        ) {
            self.toggle_panel(Panel::Settings);
        }
        if button(
            ui,
            right(36.),
            if self.fullscreen { "↙" } else { "⛶" },
            tr("Full screen  ·  F", "На весь экран  ·  F"),
            false,
        ) {
            self.toggle_fullscreen(ui.ctx());
        }
    }

    fn popup(&mut self, ui: &mut Ui) {
        let Some(panel) = self.panel else { return };
        let screen = ui.max_rect();
        let height = match panel {
            Panel::Speed => 156.,
            Panel::Settings => 304.,
            Panel::Aspect | Panel::About => 208.,
            Panel::Language => 160.,
            Panel::Queue => (screen.height() - 150.).min(500.),
        }
        .min(screen.height() - 90.);
        let r = Rect::from_min_size(
            screen.right_bottom() - vec2(MENU_WIDTH + 20., height + 84.),
            vec2(MENU_WIDTH, height),
        );
        ui.interact(r, ui.id().with("popup"), Sense::click());
        ui.painter().rect_filled(r, 16, PANEL);
        ui.painter().rect_stroke(
            r,
            16,
            (1., Color32::from_white_alpha(26)),
            StrokeKind::Inside,
        );
        let padding = if panel == Panel::Queue { 16. } else { 8. };
        let mut inner = ui.new_child(
            UiBuilder::new()
                .id_salt("popup")
                .max_rect(r.shrink(padding)),
        );
        let ui = &mut inner;
        if panel != Panel::Queue {
            ui.spacing_mut().item_spacing.y = 0.;
        }
        let p = &mut self.player;
        match panel {
            Panel::Settings => {
                if menu_row(ui, "🎧", tr("Stereo", "Стерео"), Row::Switch(p.stereo))
                    .on_hover_text(tr(
                        "Turn off to select audio channels automatically",
                        "Выключите для автоматического выбора каналов",
                    ))
                    .clicked()
                {
                    p.set_stereo(!p.stereo);
                }
                if menu_row(
                    ui,
                    "📌",
                    tr("Always on top", "Поверх всех окон"),
                    Row::Switch(self.pinned),
                )
                .clicked()
                {
                    self.pin(ui.ctx());
                }
                if menu_row(
                    ui,
                    "⛶",
                    tr("Aspect ratio", "Формат кадра"),
                    Row::Submenu(self.player.aspect.label()),
                )
                .clicked()
                {
                    self.panel = Some(Panel::Aspect);
                }
                let speed = speed_label(self.player.speed);
                if menu_row(
                    ui,
                    "⏱",
                    tr("Playback speed", "Скорость воспроизведения"),
                    Row::Submenu(&speed),
                )
                .clicked()
                {
                    self.panel = Some(Panel::Speed);
                }
                if menu_row(
                    ui,
                    "Aa",
                    tr("Language", "Язык"),
                    Row::Submenu(tr("English", "Русский")),
                )
                .clicked()
                {
                    self.panel = Some(Panel::Language);
                }
                if menu_row(ui, "ℹ", tr("About", "О плеере"), Row::Submenu(VERSION)).clicked()
                {
                    self.panel = Some(Panel::About);
                }
            }
            Panel::About => {
                if menu_row(ui, "‹", tr("About", "О плеере"), Row::Back).clicked() {
                    self.panel = Some(Panel::Settings);
                }
                ui.add_space(12.);
                ui.horizontal(|ui| {
                    ui.add_space(6.);
                    ui.image((self.logo.id(), vec2(32., 32.)));
                    ui.label(RichText::new("Prosto Player").size(19.).strong());
                    ui.label(RichText::new(format!("{VERSION}  ·  MIT")).color(SUB));
                });
                ui.add_space(8.);
                let link_color = Color32::from_rgb(255, 115, 137);
                for (label, text, url) in [
                    (
                        tr("Project", "Проект"),
                        "TAZAQ/prosto-player ↗",
                        "https://github.com/TAZAQ/prosto-player",
                    ),
                    (
                        tr("Author", "Автор"),
                        "Vladislav Chesnov (@TAZAQ) ↗",
                        "https://github.com/TAZAQ",
                    ),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_space(12.);
                        ui.add_sized([72., 38.], Label::new(RichText::new(label).color(SUB)));
                        ui.hyperlink_to(RichText::new(text).size(14.).color(link_color), url);
                    });
                }
            }
            Panel::Language => {
                if menu_row(ui, "‹", tr("Language", "Язык"), Row::Back).clicked() {
                    self.panel = Some(Panel::Settings);
                }
                for (russian, code, name) in [(false, "EN", "English"), (true, "RU", "Русский")]
                {
                    if menu_row(ui, code, name, Row::Choice(locale::russian() == russian)).clicked()
                    {
                        p.toast = None;
                        if let Err(e) = locale::select(russian) {
                            p.notify(format!(
                                "{} · {e}",
                                tr("Could not save language", "Не удалось сохранить язык")
                            ));
                        }
                        self.panel = Some(Panel::Settings);
                        ui.ctx().request_repaint();
                    }
                }
            }
            Panel::Aspect => {
                if menu_row(ui, "‹", tr("Aspect ratio", "Формат кадра"), Row::Back).clicked()
                {
                    self.panel = Some(Panel::Settings);
                }
                for (aspect, glyph) in [
                    (Aspect::Original, "⛶"),
                    (Aspect::Crop, "✂"),
                    (Aspect::Stretch, "↔"),
                ] {
                    if menu_row(ui, glyph, aspect.label(), Row::Choice(p.aspect == aspect))
                        .clicked()
                    {
                        p.set_aspect(aspect);
                    }
                }
            }
            Panel::Speed => {
                if menu_row(
                    ui,
                    "‹",
                    tr("Playback speed", "Скорость воспроизведения"),
                    Row::Back,
                )
                .clicked()
                {
                    self.panel = Some(Panel::Settings);
                }
                let track = rect(r.left_top() + vec2(155., 84.), 254., 30.);
                if let (_, Some(value)) = slider(
                    ui,
                    tr("Speed", "Скорость"),
                    track,
                    (p.speed - 0.25) / 2.75,
                    ACCENT,
                ) {
                    p.set_speed(value * 2.75 + 0.25);
                }
                ui.painter().text(
                    r.left_top() + vec2(352., 84.),
                    Align2::RIGHT_CENTER,
                    speed_label(p.speed),
                    FontId::proportional(14.),
                    TEXT,
                );
                for (i, speed) in [0.5, 1., 1.5, 2., 3.].into_iter().enumerate() {
                    let center = r.left_top() + vec2(44. + 72. * i as f32, 127.);
                    let preset = Button::new(RichText::new(speed_label(speed)).size(14.))
                        .selected(p.speed == speed)
                        .corner_radius(8);
                    if ui
                        .place(rect(center, 64., 36.), preset)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        p.set_speed(speed);
                    }
                }
            }
            Panel::Queue => {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  {}",
                            tr("Playlist", "Плейлист"),
                            p.queue.items.len()
                        ))
                        .size(16.),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(RichText::new("×").size(21.))
                            .on_hover_text(tr("Close", "Закрыть"))
                            .clicked()
                        {
                            self.panel = None;
                        }
                        if ui
                            .button(RichText::new("+").size(21.))
                            .on_hover_text(tr("Add files", "Добавить файлы"))
                            .clicked()
                            && let Some(paths) = rfd::FileDialog::new()
                                .set_title(tr("Add files", "Добавить файлы"))
                                .pick_files()
                        {
                            p.add(paths, false);
                        }
                    });
                });
                if !self.plugins.is_empty() {
                    ScrollArea::vertical()
                        .id_salt("plugins")
                        .max_height(ui.available_height() / 2.)
                        .min_scrolled_height(0.)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            for (i, plugin) in self.plugins.iter_mut().enumerate() {
                                let actions = ui.push_id(i, |ui| plugin_view(ui, &mut plugin.view));
                                for action in actions.inner {
                                    plugin.send(action);
                                }
                            }
                        });
                }
                ui.add_space(8.);
                ui.separator();
                if p.queue.items.is_empty() {
                    ui.label(
                        RichText::new(tr(
                            "Drop files here or click +",
                            "Перетащите файлы или нажмите +",
                        ))
                        .color(SUB),
                    );
                }
                let mut remove = None;
                let list = ScrollArea::vertical().min_scrolled_height(0.);
                list.show_rows(ui, 40., p.queue.items.len(), |ui, range| {
                    for i in range {
                        ui.horizontal(|ui| {
                            let name = p.queue.items[i].title();
                            let active = Some(i) == p.queue.current;
                            let num = if active {
                                "▶".to_owned()
                            } else {
                                (i + 1).to_string()
                            };
                            let text = RichText::new(format!("{num}    {name}")).size(14.);
                            let row = Button::new((text, Atom::grow()))
                                .selected(active)
                                .truncate()
                                .corner_radius(7);
                            let hint = match &p.queue.items[i] {
                                Item::Local(path) => path.display().to_string(),
                                Item::Stream { .. } => name,
                            };
                            if ui
                                .add_sized([ui.available_width() - 42., 40.], row)
                                .on_hover_text(hint)
                                .clicked()
                            {
                                p.play(i);
                            }
                            if ui
                                .small_button(RichText::new("×").size(18.))
                                .on_hover_text(tr("Remove from playlist", "Убрать из плейлиста"))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                        });
                    }
                });
                if let Some(i) = remove {
                    if let Some(Item::Stream { plugin, stream }) = p.remove(i) {
                        self.plugins[plugin].send(Message::Removed { id: stream.id });
                    }
                    if p.queue.items.is_empty() {
                        ui.ctx()
                            .send_viewport_cmd(Cmd::Title("Prosto Player".into()));
                    }
                }
            }
        }
    }
}

// The plugin answers later, so a check mark changes here at once.
fn plugin_view(ui: &mut Ui, view: &mut [Element]) -> Vec<Message> {
    let mut actions = Vec::new();
    for element in view {
        match element {
            Element::Text { text } => {
                ui.label(text.as_str());
            }
            Element::Input { id, hint, button } => {
                let key = ui.id().with(&*id);
                let mut text: String = ui.data(|d| d.get_temp(key)).unwrap_or_default();
                let submit = ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let clicked = ui.button(button.as_str()).clicked();
                        let field = TextEdit::singleline(&mut text)
                            .id(key)
                            .hint_text(hint.as_str())
                            .desired_width(f32::INFINITY);
                        let field = ui.add(field);
                        clicked || field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                    })
                });
                if submit.inner.inner {
                    actions.push(Message::Submit {
                        id: id.clone(),
                        text: text.clone(),
                    });
                }
                ui.data_mut(|d| d.insert_temp(key, text));
            }
            Element::Button { id, text } => {
                let button = ui.push_id(&*id, |ui| ui.button(text.as_str()));
                if button.inner.clicked() {
                    actions.push(Message::Click { id: id.clone() });
                }
            }
            Element::Check { id, text, on } => {
                let check = ui.push_id(&*id, |ui| ui.checkbox(on, text.as_str()));
                if check.inner.changed() {
                    actions.push(Message::Check {
                        id: id.clone(),
                        on: *on,
                    });
                }
            }
            Element::Progress { value } => {
                ui.add(ProgressBar::new(*value).desired_height(6.).fill(ACCENT));
            }
        }
    }
    actions
}

fn resize_edges(ui: &Ui) {
    use ResizeDirection::*;
    let r = ui.max_rect();
    let Some(pos) = ui.ctx().pointer_hover_pos() else {
        return;
    };
    let (direction, cursor) = match (
        pos.x < 6.,
        pos.x > r.width() - 6.,
        pos.y < 6.,
        pos.y > r.height() - 6.,
    ) {
        (true, _, true, _) => (NorthWest, CursorIcon::ResizeNwSe),
        (true, _, _, true) => (SouthWest, CursorIcon::ResizeNeSw),
        (_, true, true, _) => (NorthEast, CursorIcon::ResizeNeSw),
        (_, true, _, true) => (SouthEast, CursorIcon::ResizeNwSe),
        (true, _, _, _) => (West, CursorIcon::ResizeHorizontal),
        (_, true, _, _) => (East, CursorIcon::ResizeHorizontal),
        (_, _, true, _) => (North, CursorIcon::ResizeVertical),
        (_, _, _, true) => (South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ui.ctx().set_cursor_icon(cursor);
    if ui.input(|i| i.pointer.primary_pressed()) {
        ui.ctx().send_viewport_cmd(Cmd::BeginResize(direction));
    }
}

#[test]
fn controls_stay_dark_with_light_system_theme() {
    let ctx = Context::default();
    let _logo = setup(
        &ctx,
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap(),
    );
    let input = RawInput {
        system_theme: Some(Theme::Light),
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| {
        assert!(ctx.style().visuals.dark_mode);
        assert_eq!(
            ctx.style().visuals.widgets.inactive.weak_bg_fill,
            Color32::TRANSPARENT
        );
    });
}

#[test]
fn default_fonts_cover_controls_and_russian() {
    let ctx = Context::default();
    let _ = ctx.run(RawInput::default(), |ctx| {
        ctx.fonts_mut(|fonts| {
            let text = FontId::proportional(18.);
            for ch in "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя…·×+▶⏸⏮⏭🔊🔉🔇📂⚙☰📌⛶↙↔🎧✔‹›⏱✂ℹ↗".chars() {
                assert!(fonts.has_glyph(&text, ch), "missing {ch}");
            }
            assert!(fonts.has_glyphs(&FontId::monospace(19.), "×−□▢"));
        });
    });
}
