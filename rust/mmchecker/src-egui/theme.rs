//! Токены дизайна: палитра (порт App.xaml — единый источник цветов), шрифты,
//! helpers анимаций и отрисовки рамки окна. Порт визуального языка WPF-версии
//! в immediate-mode: все цвета и размеры берутся только отсюда.

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    Shape, Stroke, StrokeKind, Vec2,
};

// ---------- Палитра (App.xaml) ----------

/// Фон страниц #141416 (App.xaml BgBrush) — сейчас под градиентом рамки,
/// остаётся частью палитры (единый источник цветов).
#[allow(dead_code)]
pub const BG: Color32 = Color32::from_rgb(0x14, 0x14, 0x16);
pub const CARD: Color32 = Color32::from_rgb(0x23, 0x23, 0x27);
pub const INPUT: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x1E);
/// Hairline-каёмка «поднятых» поверхностей: белый 8% (#14FFFFFF в ARGB WPF).
pub const HAIRLINE: Color32 = Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 20);
pub const HOVER: Color32 = Color32::from_rgb(0x2D, 0x2D, 0x33);
pub const HOVER_STRONG: Color32 = Color32::from_rgb(0x3A, 0x3A, 0x41);
pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF5, 0xF5, 0xF7);
pub const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xA6, 0xA6, 0xAE);
pub const TERTIARY: Color32 = Color32::from_rgb(0x8E, 0x8E, 0x96);
pub const ACCENT: Color32 = Color32::from_rgb(0x0A, 0x84, 0xFF);
pub const ACCENT_HOVER: Color32 = Color32::from_rgb(0x33, 0x95, 0xFF);
pub const ACCENT_PRESSED: Color32 = Color32::from_rgb(0x00, 0x60, 0xDF);
/// Осветлённый акцент для текста: #0A84FF на карточке даёт ~3.8:1,
/// а тексту по HIG нужно ≥ 4.5:1 (#6CB2FF — 5.25:1).
pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0x6C, 0xB2, 0xFF);
/// Мягкая подложка акцента (12% синего) — для «живых» состояний.
pub const ACCENT_SOFT: Color32 = Color32::from_rgba_premultiplied(0x0A, 0x84, 0xFF, 31);
/// Каёмка акцентной подложки (GameRow): #260A84FF.
pub const ACCENT_SOFT_BORDER: Color32 = Color32::from_rgba_premultiplied(0x0A, 0x84, 0xFF, 38);

pub const SUCCESS: Color32 = Color32::from_rgb(0x30, 0xD1, 0x58);
pub const WARNING: Color32 = Color32::from_rgb(0xFF, 0xD6, 0x0A);
pub const ERROR: Color32 = Color32::from_rgb(0xFF, 0x5F, 0x57);
pub const IDLE: Color32 = Color32::from_rgb(0x8E, 0x8E, 0x96);

// Тумблер (FlatSwitch): трек 40×24, бегунок 20, slide 160 мс.
pub const TRACK_OFF: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x50);
pub const TRACK_OFF_HOVER: Color32 = Color32::from_rgb(0x5C, 0x5C, 0x64);
pub const THUMB: Color32 = Color32::WHITE;

// Поля ввода и кнопки.
pub const INPUT_BORDER: Color32 = Color32::from_rgb(0x2E, 0x2E, 0x34);
pub const INPUT_BORDER_HOVER: Color32 = Color32::from_rgb(0x4A, 0x4A, 0x52);

// Кнопки закрытия: мягкий красный при наведении ( духе macOS).
pub const CLOSE_HOVER_BG: Color32 = Color32::from_rgb(0x2B, 0x22, 0x25);
pub const CLOSE_HOVER_FG: Color32 = Color32::from_rgb(0xFF, 0x8A, 0x80);
pub const CLOSE_PRESS_BG: Color32 = Color32::from_rgb(0x3A, 0x2A, 0x2E);
pub const CLOSE_PRESS_FG: Color32 = Color32::from_rgb(0xFF, 0x5F, 0x57);

// Таблица истории.
pub const ROW_ZEBRA: Color32 = Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 11); // #0BFFFFFF
pub const SCROLL_THUMB: Color32 = Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 52); // #34FFFFFF
pub const SCROLL_THUMB_HOVER: Color32 = Color32::from_rgba_premultiplied(0xFF, 0xFF, 0xFF, 77); // #4DFFFFFF

// Градиент рамки окна: «источник света» сверху (HIG › Color).
pub const WIN_GRAD_TOP: Color32 = Color32::from_rgb(0x1B, 0x1B, 0x1F);
pub const WIN_GRAD_BOTTOM: Color32 = Color32::from_rgb(0x13, 0x13, 0x16);
/// Радиус скругления рамки окна.
pub const WIN_RADIUS: f32 = 14.0;
/// Прозрачное поле вокруг рамки окна (в него рисуется тень).
pub const WIN_MARGIN: f32 = 10.0;

// ---------- Шрифты ----------

/// Segoe UI (основной), Segoe UI Bold (вместо SemiBold — отдельного файла нет),
/// Consolas (моноширинный для технических данных), Segoe MDL2 Assets (иконки).
/// Все шрифты встроены в бинарник (~2.6 МБ) — одинаковый рендер на любой машине.
pub fn setup_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "segoe".to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/segoeui.ttf"
        ))),
    );
    fonts.font_data.insert(
        "segoe_bold".to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/segoeuib.ttf"
        ))),
    );
    fonts.font_data.insert(
        "consola".to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/consola.ttf"
        ))),
    );
    fonts.font_data.insert(
        "segmdl2".to_owned(),
        std::sync::Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/segmdl2.ttf"
        ))),
    );

    // Основной текст — Segoe UI (первым в пропорциональном семействе).
    if let Some(list) = fonts.families.get_mut(&FontFamily::Proportional) {
        list.insert(0, "segoe".to_owned());
    }
    // Технические данные (код, версия, время) — моноширинный.
    if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
        list.insert(0, "consola".to_owned());
    }
    // Полужирное начертание (вместо SemiBold — отдельного файла нет).
    fonts.families.insert(
        FontFamily::Name("segoe_bold".into()),
        vec!["segoe_bold".to_owned()],
    );
    // Иконки Segoe MDL2 Assets — отдельное семейство.
    fonts
        .families
        .insert(FontFamily::Name("mdl2".into()), vec!["segmdl2".to_owned()]);

    ctx.set_fonts(fonts);
}

/// Идентификаторы шрифтов по размерам и начертаниям (HIG › Typography).
pub fn font_body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("segoe_bold".into()))
}
pub fn font_mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn font_icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("mdl2".into()))
}

// ---------- Визуалы ----------

pub fn setup_visuals(ctx: &Context) {
    let mut visuals = egui::Visuals::dark();
    // Рамка окна рисуется вручную (градиент + hairline + тень) — фон панели прозрачный.
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = Color32::TRANSPARENT;
    visuals.window_stroke = Stroke::NONE;
    visuals.extreme_bg_color = INPUT;
    visuals.faint_bg_color = Color32::from_rgb(0x2A, 0x2A, 0x2E);
    visuals.hyperlink_color = ACCENT_TEXT;
    visuals.selection.bg_fill = ACCENT;
    visuals.selection.stroke = Stroke::new(1.0, ACCENT);
    // Hover/press виджетов — палитра App.xaml.
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.active.weak_bg_fill = HOVER_STRONG;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    ctx.set_visuals(visuals);
}

// ---------- Анимации ----------

/// CubicEase EaseInOut (WPF CubicEase, EasingMode.EaseInOut).
pub fn cubic_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
    }
}

/// CubicEase EaseOut.
pub fn cubic_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub fn lerp_pos2(a: Pos2, b: Pos2, t: f32) -> Pos2 {
    Pos2::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

pub fn lerp_vec2(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    Vec2::new(lerp(a.x, b.x, t), lerp(a.y, b.y, t))
}

/// Множитель альфы для fade-in окна (CubicEase EaseOut уже применён снаружи).
pub fn fade(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_premultiplied(
        color.r(),
        color.g(),
        color.b(),
        ((color.a() as f32) * alpha) as u8,
    )
}

/// Цвет градиента окна в точке по y (линейная интерполяция VERTEX-целей).
pub fn win_gradient_at(y: f32, frame: Rect) -> Color32 {
    let t = ((y - frame.top()) / frame.height().max(1.0)).clamp(0.0, 1.0);
    Color32::from_rgb(
        lerp(WIN_GRAD_TOP.r() as f32, WIN_GRAD_BOTTOM.r() as f32, t) as u8,
        lerp(WIN_GRAD_TOP.g() as f32, WIN_GRAD_BOTTOM.g() as f32, t) as u8,
        lerp(WIN_GRAD_TOP.b() as f32, WIN_GRAD_BOTTOM.b() as f32, t) as u8,
    )
}

// ---------- Рамка окна ----------

/// Рисует рамку окна: мягкая тень (BlurRadius 28, Opacity 0.55), градиентный
/// фон (#1B1B1F → #131316), hairline-каёмка #1AFFFFFF, радиус 14.
/// `outer` — весь прямоугольник окна (включая прозрачное поле вокруг рамки).
pub fn draw_window_frame(painter: &egui::Painter, outer: Rect, alpha: f32) {
    let frame = Rect::from_two_pos(
        outer.min + Vec2::splat(WIN_MARGIN),
        outer.max - Vec2::splat(WIN_MARGIN),
    );
    draw_frame_rect(painter, frame, alpha);
}

/// Рамка карточки-оверлея (update-prompt): та же система, что и у окна —
/// градиент, hairline-каёмка, мягкая тень. `rect` — уже готовая видимая рамка.
pub fn draw_panel_frame(painter: &egui::Painter, rect: Rect, alpha: f32) {
    draw_frame_rect(painter, rect, alpha);
}

/// Общая реализация рамки: тень + градиент + углы + hairline по `frame`.
fn draw_frame_rect(painter: &egui::Painter, frame: Rect, alpha: f32) {
    // Тень: набор расширяющихся скруглённых обводок с убывающей альфой —
    // имитация мягкого blur (egui не имеет гауссова размытия).
    let shadow_layers = 7;
    for i in (1..=shadow_layers).rev() {
        let expand = i as f32 * 3.5;
        let falloff = 1.0 - (i as f32 - 1.0) / shadow_layers as f32;
        let a = (140.0 * falloff * falloff * alpha) as u8; // 0.55 * 255 ≈ 140
        painter.add(Shape::rect_stroke(
            frame.expand(expand),
            CornerRadius::same((WIN_RADIUS + expand) as u8),
            Stroke::new(7.0, Color32::from_rgba_premultiplied(0, 0, 0, a)),
            StrokeKind::Middle,
        ));
    }

    // Градиентный фон: три полосы (верх/середина/низ) + секторы-веера углов.
    let r = WIN_RADIUS;
    let (top, bottom, left, right) = (frame.top(), frame.bottom(), frame.left(), frame.right());

    // Средняя полоса — на всю ширину, градиент по её краям.
    painter.add(Shape::gradient_rect(
        Rect::from_two_pos(
            Pos2::new(left, top + r),
            Pos2::new(right, bottom - r),
        ),
        egui::Direction::TopDown,
        [win_gradient_at(top + r, frame), win_gradient_at(bottom - r, frame)],
    ));
    // Верхняя и нижняя полосы — между углами.
    painter.add(Shape::gradient_rect(
        Rect::from_two_pos(
            Pos2::new(left + r, top),
            Pos2::new(right - r, top + r),
        ),
        egui::Direction::TopDown,
        [win_gradient_at(top, frame), win_gradient_at(top + r, frame)],
    ));
    painter.add(Shape::gradient_rect(
        Rect::from_two_pos(
            Pos2::new(left + r, bottom - r),
            Pos2::new(right - r, bottom),
        ),
        egui::Direction::TopDown,
        [win_gradient_at(bottom - r, frame), win_gradient_at(bottom, frame)],
    ));
    // Углы: секторы-веера. Цвет — константа на угол (Δ градиента на 14 px
    // ≈ 0.5/255 — seam не виден).
    corner_fan(painter, Pos2::new(left + r, top + r), 180.0, 270.0, r, frame, alpha);
    corner_fan(painter, Pos2::new(right - r, top + r), 270.0, 360.0, r, frame, alpha);
    corner_fan(painter, Pos2::new(right - r, bottom - r), 0.0, 90.0, r, frame, alpha);
    corner_fan(painter, Pos2::new(left + r, bottom - r), 90.0, 180.0, r, frame, alpha);

    // Hairline-каёмка по периметру (#1AFFFFFF).
    painter.add(Shape::rect_stroke(
        frame,
        CornerRadius::same(WIN_RADIUS as u8),
        Stroke::new(1.0, fade(HAIRLINE, alpha)),
        StrokeKind::Middle,
    ));
}

/// Сектор круга (четверть) — скругление угла рамки окна.
fn corner_fan(
    painter: &egui::Painter,
    center: Pos2,
    a0: f32,
    a1: f32,
    radius: f32,
    frame: Rect,
    alpha: f32,
) {
    // Цвет градиента в середине углового участка (по y центра дуги).
    let color = win_gradient_at(center.y, frame);
    let mut pts = vec![center];
    for i in 0..=10 {
        let a = (a0 + (a1 - a0) * i as f32 / 10.0).to_radians();
        pts.push(center + Vec2::new(a.cos(), a.sin()) * radius);
    }
    painter.add(egui::epaint::PathShape::convex_polygon(
        pts,
        fade(color, alpha),
        Stroke::NONE,
    ));
}