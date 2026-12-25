//! Виджеты приложения: кнопки, тумблеры, радиокнопки, орб статуса, ссылки,
//! карточки — всё рисуется вручную (Painter + Shape) как пиксель-в-пиксель
//! порты стилей App.xaml (immediate-mode: полный контроль hover/press/анимаций).

use std::time::{Duration, Instant};

use egui::{
    Align2, Color32, CornerRadius, Frame, Id, Margin, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, TextEdit, Ui, Vec2,
};

use crate::theme;

// ---------- Хелперы ----------

/// Цвет с учётом глобального множителя fade-in окна.
#[inline]
pub fn c(color: Color32, alpha: f32) -> Color32 {
    theme::fade(color, alpha)
}

/// Множитель прозрачности поверх собственной альфы цвета (WPF Opacity=0.85 и т.п.).
fn opacity(color: Color32, f: f32) -> Color32 {
    Color32::from_rgba_premultiplied(
        color.r(),
        color.g(),
        color.b(),
        ((color.a() as f32) * f) as u8,
    )
}

/// Результат нажатия кнопки.
#[derive(Clone, Copy)]
pub struct Btn {
    pub clicked: bool,
    #[allow(dead_code)]
    pub hovered: bool,
    #[allow(dead_code)]
    pub pressed: bool,
}

// ---------- Кнопки ----------

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonStyle {
    /// Filled accent (AccentButton): padding 20,8, MinHeight 34.
    Accent,
    /// Secondary/Ghost (GhostButton): INPUT фон + hairline-рамка, padding 14,8.
    Secondary,
}

/// Размер кнопки: текст + паддинги (как ContentPresenter Margin в WPF).
pub fn button_size(painter: &egui::Painter, label: &str, style: ButtonStyle) -> Vec2 {
    let galley = painter.layout_no_wrap(
        label.to_owned(),
        theme::font_bold(13.0),
        Color32::WHITE,
    );
    match style {
        ButtonStyle::Accent => Vec2::new(galley.size().x + 40.0, (galley.size().y + 16.0).max(34.0)),
        ButtonStyle::Secondary => Vec2::new(galley.size().x + 28.0, galley.size().y + 16.0),
    }
}

pub fn draw_button(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    label: &str,
    style: ButtonStyle,
    alpha: f32,
    enabled: bool,
    id: Id,
) -> Btn {
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered() && !resp.is_pointer_button_down_on();
    let pressed = resp.is_pointer_button_down_on();

    let (bg, fg, border, mul) = match style {
        ButtonStyle::Accent => {
            // Disabled: фон HOVER + secondary-текст (триггер IsEnabled в WPF).
            let bg = if !enabled {
                theme::HOVER
            } else if pressed {
                theme::ACCENT_PRESSED
            } else if hovered {
                theme::ACCENT_HOVER
            } else {
                theme::ACCENT
            };
            let fg = if enabled { Color32::WHITE } else { theme::TEXT_SECONDARY };
            (bg, fg, None, 1.0)
        }
        ButtonStyle::Secondary => {
            let bg = if pressed {
                theme::HOVER_STRONG
            } else if hovered {
                theme::HOVER
            } else {
                theme::INPUT
            };
            let border = if hovered {
                theme::INPUT_BORDER_HOVER
            } else {
                theme::INPUT_BORDER
            };
            (bg, theme::TEXT_PRIMARY, Some(border), if enabled { 1.0 } else { 0.45 })
        }
    };

    let (mut bg, mut fg) = (bg, fg);
    if pressed && enabled {
        // WPF Opacity 0.85 на всей кнопке при нажатии.
        bg = opacity(bg, 0.85);
        fg = opacity(fg, 0.85);
    }

    painter.add(Shape::rect_filled(rect, CornerRadius::same(8), c(bg, alpha * mul)));
    if let Some(bc) = border {
        painter.add(Shape::rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0, c(bc, alpha * mul)),
            StrokeKind::Inside,
        ));
    }
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        theme::font_bold(13.0),
        c(fg, alpha * mul),
    );

    Btn {
        clicked: resp.clicked(),
        hovered: resp.hovered(),
        pressed,
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum IconButtonContent {
    /// Шестерёнка настроек (Segoe MDL2 E713).
    Gear,
    /// «Назад»: шеврон + текст (BackButton).
    Back,
    /// Крестик закрытия (WindowCloseButton): мягкий красный при наведении.
    Close,
}

/// Размер иконки-кнопки: ≥32×32 (HIG › Buttons › Hit targets); «Назад» — по содержимому.
pub fn icon_button_size(painter: &egui::Painter, content: IconButtonContent) -> Vec2 {
    match content {
        IconButtonContent::Gear | IconButtonContent::Close => Vec2::splat(32.0),
        IconButtonContent::Back => {
            let galley = painter.layout_no_wrap(
                "Назад".to_owned(),
                theme::font_body(13.0),
                Color32::WHITE,
            );
            // шеврон (~7.9) + margin 8 + текст + правый зазор 2 + padding 7×2
            Vec2::new(galley.size().x + 7.9 + 8.0 + 2.0 + 14.0, 32.0)
        }
    }
}

pub fn draw_icon_button(
    ui: &mut Ui,
    painter: &egui::Painter,
    rect: Rect,
    content: IconButtonContent,
    alpha: f32,
    id: Id,
) -> Btn {
    let resp = ui.interact(rect, id, Sense::click());
    let hovered = resp.hovered() && !resp.is_pointer_button_down_on();
    let pressed = resp.is_pointer_button_down_on();

    let (bg, fg) = match content {
        IconButtonContent::Close => {
            if pressed {
                (theme::CLOSE_PRESS_BG, theme::CLOSE_PRESS_FG)
            } else if hovered {
                (theme::CLOSE_HOVER_BG, theme::CLOSE_HOVER_FG)
            } else {
                (Color32::TRANSPARENT, theme::TEXT_SECONDARY)
            }
        }
        _ => {
            if pressed {
                (theme::HOVER_STRONG, theme::TEXT_PRIMARY)
            } else if hovered {
                (theme::HOVER, theme::TEXT_PRIMARY)
            } else {
                (Color32::TRANSPARENT, theme::TEXT_SECONDARY)
            }
        }
    };
    let (mut bg, mut fg) = (bg, fg);
    if pressed {
        bg = opacity(bg, 0.85);
        fg = opacity(fg, 0.85);
    }
    if bg.a() > 0 {
        painter.add(Shape::rect_filled(rect, CornerRadius::same(8), c(bg, alpha)));
    }

    match content {
        IconButtonContent::Gear => {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                "\u{E713}",
                theme::font_icon(15.0),
                c(fg, alpha),
            );
        }
        IconButtonContent::Close => {
            // X: M 0,0 L 12,12 M 12,0 L 0,12, stroke 1.6, по центру 12×12.
            let ctr = rect.center();
            let h = 6.0;
            let stroke = Stroke::new(1.6, c(fg, alpha));
            painter.add(Shape::line_segment(
                [Pos2::new(ctr.x - h, ctr.y - h), Pos2::new(ctr.x + h, ctr.y + h)],
                stroke,
            ));
            painter.add(Shape::line_segment(
                [Pos2::new(ctr.x + h, ctr.y - h), Pos2::new(ctr.x - h, ctr.y + h)],
                stroke,
            ));
        }
        IconButtonContent::Back => {
            let text_galley = painter.layout_no_wrap(
                "Назад".to_owned(),
                theme::font_body(13.0),
                c(fg, alpha),
            );
            let tw = text_galley.size().x;
            let total_w = 7.9 + 8.0 + tw + 2.0;
            let x0 = rect.center().x - total_w / 2.0;
            let cy = rect.center().y;
            // Шеврон M 7,1 L 1,7.5 L 7,14 (stroke 1.8, скруглённые концы).
            let px = |x: f32| x0 + x - 0.05;
            let py = |y: f32| cy + y - 7.5;
            let pts = vec![
                Pos2::new(px(7.0), py(1.0)),
                Pos2::new(px(1.0), py(7.5)),
                Pos2::new(px(7.0), py(14.0)),
            ];
            painter.add(egui::epaint::PathShape::line(
                pts,
                Stroke::new(1.8, c(fg, alpha)),
            ));
            painter.text(
                Pos2::new(x0 + 7.9 + 8.0 + tw / 2.0, cy),
                Align2::CENTER_CENTER,
                "Назад",
                theme::font_body(13.0),
                c(fg, alpha),
            );
        }
    }

    Btn {
        clicked: resp.clicked(),
        hovered: resp.hovered(),
        pressed,
    }
}

// ---------- Тумблеры (FlatSwitch) ----------

/// Тумблер: значение + анимация бегунка (160 мс, cubic ease-out — как
/// ThicknessAnimation в WPF).
pub struct ToggleState {
    pub value: bool,
    /// Линейный прогресс бегунка 0 (выкл) .. 1 (вкл) к текущей цели.
    anim: f32,
    /// Прогресс на момент последнего переключения (для ease-out от текущего положения).
    anim_from: f32,
    anim_start: Option<Instant>,
}

impl ToggleState {
    pub fn new(value: bool) -> Self {
        Self {
            value,
            anim: if value { 1.0 } else { 0.0 },
            anim_from: 0.0,
            anim_start: None,
        }
    }

    pub fn set(&mut self, value: bool, now: Instant) {
        if self.value != value {
            self.value = value;
            self.anim_from = self.anim;
            self.anim_start = Some(now);
        }
    }

    /// Идёт ли анимация (нужно для request_repaint).
    pub fn animating(&self) -> bool {
        self.anim_start.is_some()
    }

    /// Прогресс с учётом анимации; при достижении цели анимация завершается.
    pub fn progress(&mut self, _now: Instant) -> f32 {
        let Some(start) = self.anim_start else {
            return self.anim;
        };
        let t = (start.elapsed().as_secs_f32() / TOGGLE_ANIM.as_secs_f32()).min(1.0);
        let target = if self.value { 1.0 } else { 0.0 };
        self.anim = theme::lerp(self.anim_from, target, theme::cubic_out(t));
        if t >= 1.0 {
            self.anim_start = None;
            self.anim = target;
        }
        self.anim
    }
}

pub const TOGGLE_ROW_H: f32 = 24.0;
pub const TOGGLE_ANIM: Duration = Duration::from_millis(160);

/// Строка тумблера: переключатель 40×24 слева, подпись справа (как в шаблоне
/// WPF). Область клика — переключатель + подпись. Возвращает, кликнул ли
/// пользователь (значение и анимация меняются внутри).
pub fn draw_toggle_row(
    ui: &mut Ui,
    painter: &egui::Painter,
    origin: Pos2,
    max_width: f32,
    label: &str,
    state: &mut ToggleState,
    alpha: f32,
    now: Instant,
    id: Id,
) -> bool {
    let label_font = theme::font_body(13.0);
    let label_galley =
        painter.layout_no_wrap(label.to_owned(), label_font, c(theme::TEXT_PRIMARY, alpha));
    let row_w = (50.0 + label_galley.size().x).min(max_width);
    let row_rect = Rect::from_min_size(origin, Vec2::new(row_w, TOGGLE_ROW_H));

    let resp = ui.interact(row_rect, id, Sense::click());
    let clicked = resp.clicked();
    if clicked {
        state.set(!state.value, now);
    }
    let progress = state.progress(now);
    let hovered = resp.hovered() && !resp.is_pointer_button_down_on();
    let pressed = resp.is_pointer_button_down_on();

    // Трек: выключенный виден всегда, включённый проявляется поверх (Opacity
    // TrackOn в WPF — дешёвая анимация).
    let track = Rect::from_min_size(row_rect.min, Vec2::new(40.0, 24.0));
    let off = if hovered {
        theme::TRACK_OFF_HOVER
    } else {
        theme::TRACK_OFF
    };
    let on = if hovered {
        theme::ACCENT_HOVER
    } else {
        theme::ACCENT
    };
    painter.add(Shape::rect_filled(track, CornerRadius::same(12), c(off, alpha)));
    if progress > 0.004 {
        painter.add(Shape::rect_filled(
            track,
            CornerRadius::same(12),
            c(opacity(on, progress), alpha),
        ));
    }

    // Бегунок: 20×20 CR10; при нажатии растягивается до 23 (тактильный отклик iOS).
    let (tw, tx) = if pressed {
        if state.value {
            (23.0, 15.0)
        } else {
            (23.0, 2.0)
        }
    } else {
        (20.0, 2.0 + progress * 16.0)
    };
    let thumb = Rect::from_min_size(
        Pos2::new(track.min.x + tx, track.center().y - 10.0),
        Vec2::new(tw, 20.0),
    );
    painter.add(Shape::rect_filled(thumb, CornerRadius::same(10), c(theme::THUMB, alpha)));

    // Кольцо клавиатурного фокуса.
    if resp.has_focus() {
        painter.add(Shape::rect_stroke(
            track.expand(3.0),
            CornerRadius::same(14),
            Stroke::new(2.0, c(theme::ACCENT, alpha)),
            StrokeKind::Middle,
        ));
    }

    // Подпись.
    painter.galley(
        Pos2::new(
            track.max.x + 10.0,
            row_rect.center().y - label_galley.size().y / 2.0,
        ),
        label_galley,
        c(theme::TEXT_PRIMARY, alpha),
    );

    clicked
}

// ---------- Радиокнопки (FlatRadio) ----------

pub const RADIO_ROW_H: f32 = 20.0;

/// Строка радиокнопки: кольцо 20×20 + подпись. Область клика — кольцо + подпись.
/// Возвращает, кликнул ли пользователь (выбор меняет вызывающая сторона).
pub fn draw_radio_row(
    ui: &mut Ui,
    painter: &egui::Painter,
    origin: Pos2,
    max_width: f32,
    label: &str,
    selected: bool,
    alpha: f32,
    id: Id,
) -> bool {
    let label_font = theme::font_body(13.0);
    let label_galley =
        painter.layout_no_wrap(label.to_owned(), label_font, c(theme::TEXT_PRIMARY, alpha));
    let row_w = (30.0 + label_galley.size().x).min(max_width);
    let row_rect = Rect::from_min_size(origin, Vec2::new(row_w, RADIO_ROW_H));

    let resp = ui.interact(row_rect, id, Sense::click());
    let clicked = resp.clicked();
    let hovered = resp.hovered() && !resp.is_pointer_button_down_on();
    let pressed = resp.is_pointer_button_down_on();

    let ring_rect = Rect::from_min_size(row_rect.min, Vec2::splat(20.0));
    let center = ring_rect.center();

    let focused = resp.has_focus();
    let ring_color = if focused {
        theme::ACCENT
    } else if selected {
        if hovered {
            theme::ACCENT_HOVER
        } else {
            theme::ACCENT
        }
    } else if hovered {
        Color32::from_rgb(0x6B, 0x6B, 0x73)
    } else {
        Color32::from_rgb(0x48, 0x48, 0x4E)
    };
    let ring_w = if focused { 2.0 } else { 1.5 };

    painter.add(Shape::circle_filled(center, 10.0, c(theme::INPUT, alpha)));
    painter.add(Shape::circle_stroke(
        center,
        10.0,
        Stroke::new(ring_w, c(ring_color, alpha)),
    ));

    if selected {
        let dot = if pressed {
            opacity(theme::ACCENT, 0.75)
        } else {
            theme::ACCENT
        };
        painter.add(Shape::circle_filled(center, 4.5, c(dot, alpha)));
    }

    painter.galley(
        Pos2::new(
            ring_rect.max.x + 10.0,
            row_rect.center().y - label_galley.size().y / 2.0,
        ),
        label_galley,
        c(theme::TEXT_PRIMARY, alpha),
    );

    clicked
}

// ---------- Орб статуса ----------

/// Глиф круглой кнопки статуса: «!» / пуск / стоп.
#[derive(Clone, Copy, PartialEq)]
pub enum OrbGlyph {
    Warning,
    Play,
    Stop,
}

/// Орб статуса: свечение + дышащая pulse-волна + тонированный диск + кольцо +
/// глиф (64×64, порт StatusButtonHost). `pulse_t` — фаза pulse 2.4 с (0..1),
/// `scale` — сжатие при нажатии (0.92..1), `glow_opacity` — свечение (0.55).
/// Кольцо, диск и глиф — одного цвета (`color`). Возвращает отклик кнопки.
pub fn draw_orb(
    ui: &mut Ui,
    painter: &egui::Painter,
    host_rect: Rect,
    color: Color32,
    glyph: OrbGlyph,
    pulse_t: f32,
    glow_opacity: f32,
    scale: f32,
    alpha: f32,
    id: Id,
) -> Btn {
    let resp = ui.interact(host_rect, id, Sense::click());
    let center = host_rect.center();
    let s = scale;

    // Свечение (DropShadowEffect BlurRadius 20): концентрические круги с
    // убывающей альфой — имитация мягкого blur.
    if glow_opacity > 0.004 {
        let steps = 9usize;
        for i in (0..steps).rev() {
            let r = (31.0 + i as f32 * 2.4) * s;
            let fall = 1.0 - i as f32 / steps as f32;
            let a = glow_opacity * 0.30 * fall * fall;
            if a > 0.004 {
                painter.add(Shape::circle_filled(
                    center,
                    r,
                    Color32::from_rgba_premultiplied(
                        color.r(),
                        color.g(),
                        color.b(),
                        (a * 255.0 * alpha) as u8,
                    ),
                ));
            }
        }
    }

    // Дышащая pulse-волна: scale 1 → 1.22, opacity 0.4 → 0 за 2.4 с
    // (обводка масштабируется вместе с эллипсом).
    let pulse_scale = 1.0 + 0.22 * pulse_t;
    let pulse_a = 0.4 * (1.0 - pulse_t);
    if pulse_a > 0.004 {
        painter.add(Shape::circle_stroke(
            center,
            31.0 * pulse_scale * s,
            Stroke::new(
                1.5 * pulse_scale * s,
                c(opacity(color, pulse_a), alpha),
            ),
        ));
    }

    // Тонированный диск (16% цвета кольца) и цветное кольцо.
    painter.add(Shape::circle_filled(
        center,
        27.0 * s,
        c(opacity(color, 0.16), alpha),
    ));
    painter.add(Shape::circle_stroke(
        center,
        31.0 * s,
        Stroke::new(2.5 * s, c(color, alpha)),
    ));

    // Глиф — того же цвета, что и кольцо.
    match glyph {
        OrbGlyph::Warning => {
            painter.text(
                center + Vec2::Y * (-3.0 * s),
                Align2::CENTER_CENTER,
                "!",
                theme::font_bold(28.0 * s),
                c(color, alpha),
            );
        }
        OrbGlyph::Play => {
            // M 0,0 L 16,10 L 0,20 Z, сдвинут на 3 px вправо.
            let o = center + Vec2::X * (3.0 * s);
            let pts = vec![
                o + Vec2::new(-8.0 * s, -10.0 * s),
                o + Vec2::new(8.0 * s, 0.0),
                o + Vec2::new(-8.0 * s, 10.0 * s),
            ];
            painter.add(egui::epaint::PathShape::convex_polygon(
                pts,
                c(color, alpha),
                Stroke::NONE,
            ));
        }
        OrbGlyph::Stop => {
            let r = Rect::from_center_size(center, Vec2::splat(17.0 * s));
            painter.add(Shape::rect_filled(r, CornerRadius::same(3), c(color, alpha)));
        }
    }

    Btn {
        clicked: resp.clicked(),
        hovered: resp.hovered(),
        pressed: resp.is_pointer_button_down_on(),
    }
}

// ---------- Ссылки и подсказки ----------

/// Фрагмент подсказки: обычный текст или ссылка (Hyperlink: акцентный цвет,
/// подчёркивание только на hover).
pub struct Run<'a> {
    pub text: &'a str,
    pub link: bool,
}

/// HintText с встроенными ссылками (11.5, LineHeight 17, secondary; ссылки —
/// AccentText). Возвращает (высоту, индекс кликнутой ссылки).
pub fn linked_hint(
    ui: &mut Ui,
    painter: &egui::Painter,
    pos: Pos2,
    max_width: f32,
    runs: &[Run<'_>],
    alpha: f32,
    id: Id,
) -> (f32, Option<usize>) {
    let full: String = runs.iter().map(|r| r.text).collect();
    let chars: Vec<char> = full.chars().collect();

    // Символьные диапазоны ссылок в общем тексте.
    let mut link_ranges: Vec<(usize, usize)> = Vec::new();
    let mut char_at = 0usize;
    for r in runs {
        let n = r.text.chars().count();
        if r.link && n > 0 {
            link_ranges.push((char_at, char_at + n));
        }
        char_at += n;
    }

    // Разметка: секция на ран (цвет ссылки — акцентный).
    let font = theme::font_body(11.5);
    let mut job = egui::text::LayoutJob::default();
    job.text = full.clone();
    job.wrap.max_width = max_width;
    job.break_on_newline = true;
    let mut byte_at = 0usize;
    for r in runs {
        let len = r.text.len();
        let color = if r.link {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT_SECONDARY
        };
        let mut fmt = egui::TextFormat::simple(font.clone(), c(color, alpha));
        fmt.line_height = Some(17.0);
        job.sections.push(egui::text::LayoutSection::new(
            egui::text::ByteIndex(byte_at)..egui::text::ByteIndex(byte_at + len),
            fmt,
        ));
        byte_at += len;
    }
    let galley = painter.layout_job(job);
    painter.galley(pos, galley.clone(), c(theme::TEXT_SECONDARY, alpha));

    if link_ranges.is_empty() {
        return (galley.size().y, None);
    }

    // Хит-прямоугольники глифов ссылок: идём по строкам галлеи, сопоставляя
    // символы (пробелы на переносах могут пропускаться).
    let mut link_rects: Vec<Vec<Rect>> = vec![Vec::new(); link_ranges.len()];
    let mut cur = 0usize;
    for row in &galley.rows {
        for glyph in &row.row.glyphs {
            while cur < chars.len() && chars[cur] != glyph.chr {
                cur += 1;
            }
            if cur < chars.len() {
                for (li, (a, b)) in link_ranges.iter().enumerate() {
                    if cur >= *a && cur < *b {
                        let gr = glyph.logical_rect();
                        link_rects[li].push(Rect::from_min_size(
                            pos + row.pos.to_vec2() + gr.min.to_vec2(),
                            gr.size(),
                        ));
                    }
                }
                cur += 1;
            }
        }
        if row.ends_with_newline {
            cur += 1;
        }
    }

    // Объединённый прямоугольник для интеракции + hover по глифам.
    let mut union = Rect::NOTHING;
    for rects in &link_rects {
        for r in rects {
            union = union.union(*r);
        }
    }
    if union.min.x >= union.max.x || union.min.y >= union.max.y {
        return (galley.size().y, None);
    }
    let resp = ui.interact(union, id, Sense::click());

    let mut hovered_link: Option<usize> = None;
    if let Some(ptr) = resp.interact_pointer_pos() {
        for (li, rects) in link_rects.iter().enumerate() {
            if rects.iter().any(|r| r.contains(ptr)) {
                hovered_link = Some(li);
                break;
            }
        }
    }

    // Подчёркивание на hover (TextDecorations.Underline).
    if let Some(li) = hovered_link {
        let stroke = Stroke::new(1.0, c(theme::ACCENT_TEXT, alpha));
        for r in &link_rects[li] {
            painter.add(Shape::line_segment(
                [
                    Pos2::new(r.min.x, r.max.y + 1.0),
                    Pos2::new(r.max.x, r.max.y + 1.0),
                ],
                stroke,
            ));
        }
    }

    let clicked = if resp.clicked() { hovered_link } else { None };
    (galley.size().y, clicked)
}

/// HintText: 11.5, secondary, LineHeight 17, перенос по ширине. Возвращает высоту.
pub fn hint_text(
    painter: &egui::Painter,
    pos: Pos2,
    max_width: f32,
    text: &str,
    alpha: f32,
) -> f32 {
    let font = theme::font_body(11.5);
    let mut fmt = egui::TextFormat::simple(font, c(theme::TEXT_SECONDARY, alpha));
    fmt.line_height = Some(17.0);
    let mut job = egui::text::LayoutJob::simple_format(text.to_owned(), fmt);
    job.wrap.max_width = max_width;
    let galley = painter.layout_job(job);
    let h = galley.size().y;
    painter.galley(pos, galley, c(theme::TEXT_SECONDARY, alpha));
    h
}

// ---------- Мелкие элементы ----------

/// FieldLabel: 11, полужирный, tertiary (подписи полей и заголовков секций).
pub fn field_label(painter: &egui::Painter, pos: Pos2, text: &str, alpha: f32) {
    painter.text(
        pos,
        Align2::LEFT_TOP,
        text,
        theme::font_bold(11.0),
        c(theme::TERTIARY, alpha),
    );
}

/// Карточка «поднятой» поверхности: CARD фон + hairline-каёмка + радиус 12.
pub fn card(painter: &egui::Painter, rect: Rect, alpha: f32) {
    painter.add(Shape::rect_filled(rect, CornerRadius::same(12), c(theme::CARD, alpha)));
    painter.add(Shape::rect_stroke(
        rect,
        CornerRadius::same(12),
        Stroke::new(1.0, c(theme::HAIRLINE, alpha)),
        StrokeKind::Middle,
    ));
}

/// Разделитель: hairline 1 px.
pub fn separator(painter: &egui::Painter, x0: f32, x1: f32, y: f32, alpha: f32) {
    painter.add(Shape::line_segment(
        [Pos2::new(x0, y), Pos2::new(x1, y)],
        Stroke::new(1.0, c(theme::HAIRLINE, alpha)),
    ));
}

/// InputTextBox (моноширинный): INPUT фон, hairline-рамка CR8, паддинги 12,8;
/// hover — светлее рамка, фокус — акцент 1.5 px; disabled — opacity 0.5.
/// Возвращает (hovered, focused) — для состояния рамки следующего кадра.
pub fn code_box(
    ui: &mut Ui,
    rect: Rect,
    buf: &mut String,
    alpha: f32,
    enabled: bool,
    hovered_prev: bool,
    focused_prev: bool,
    id: Id,
) -> (bool, bool) {
    let border = if focused_prev {
        theme::ACCENT
    } else if hovered_prev {
        theme::INPUT_BORDER_HOVER
    } else {
        theme::INPUT_BORDER
    };
    let border_w = if focused_prev { 1.5 } else { 1.0 };
    let mul = if enabled { 1.0 } else { 0.5 };

    let frame = Frame::new()
        .fill(opacity(theme::INPUT, mul * alpha))
        .stroke(Stroke::new(border_w, opacity(border, mul * alpha)))
        .corner_radius(8.0)
        .inner_margin(Margin::symmetric(12, 8));

    let mut builder = TextEdit::singleline(buf)
        .id(id)
        .font(theme::font_mono(13.0))
        .text_color(opacity(theme::TEXT_PRIMARY, mul * alpha))
        .frame(frame)
        .char_limit(12)
        .desired_width(rect.width() - 24.0);
    if !enabled {
        builder = builder.interactive(false);
    }
    let resp = ui.put(rect, builder);
    (resp.hovered(), resp.has_focus())
}
