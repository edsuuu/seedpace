//! Tokens dos dois temas, fontes embutidas e o estilo que o egui usa.

use std::sync::Arc;

use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak,
    Margin, Shadow, Stroke, Style, TextStyle, Theme as EguiTheme, Vec2, Visuals,
    epaint::text::VariationCoords,
    style::{ScrollAnimation, ScrollStyle, WidgetVisuals},
};
use seedpace_core::Theme;

/// Cores com papel. Nenhuma outra cor é escrita fora deste arquivo.
#[derive(Debug, PartialEq, Eq)]
pub struct Tokens {
    pub background: Color32,
    pub surface: Color32,
    /// Seleção e cabeçalho: o pior caso de contraste.
    pub surface_2: Color32,
    /// Divisória. Não carrega informação.
    pub border: Color32,
    pub control_border: Color32,
    pub text: Color32,
    pub text_2: Color32,
    /// Água que chegou e botão principal.
    pub turquoise: Color32,
    pub on_turquoise: Color32,
    /// Foco e número em destaque.
    pub turquoise_text: Color32,
    /// Trecho do canal que ainda está seco.
    pub track: Color32,
    pub seeding: Color32,
    pub verifying: Color32,
    pub error: Color32,
}

const fn color(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

static DARK: Tokens = Tokens {
    background: color(0x0F1317),
    surface: color(0x161B21),
    surface_2: color(0x1D242B),
    border: color(0x2A333C),
    control_border: color(0x6E7E8A),
    text: color(0xE6EDF0),
    text_2: color(0x9AA7B0),
    turquoise: color(0x2DD4BF),
    on_turquoise: color(0x06211E),
    turquoise_text: color(0x2DD4BF),
    track: color(0x2A333C),
    seeding: color(0x7DD3FC),
    verifying: color(0xF2C14E),
    error: color(0xFF8A80),
};

static LIGHT: Tokens = Tokens {
    background: color(0xF6F7F8),
    surface: color(0xFFFFFF),
    surface_2: color(0xE6EBEE),
    border: color(0xD5DADF),
    control_border: color(0x6B7781),
    text: color(0x14181C),
    text_2: color(0x55616B),
    turquoise: color(0x0F766E),
    on_turquoise: color(0xFFFFFF),
    turquoise_text: color(0x0D6B64),
    track: color(0xD5DADF),
    seeding: color(0x075985),
    verifying: color(0x7A4D00),
    error: color(0xB42318),
};

pub fn tokens(theme: Theme) -> &'static Tokens {
    match theme {
        Theme::Dark => &DARK,
        Theme::Light => &LIGHT,
    }
}

/// Escurece a janela atrás de um diálogo, nos dois temas.
pub const BACKDROP: Color32 = Color32::from_black_alpha(115);
pub const RADIUS: CornerRadius = CornerRadius::same(4);
/// Altura de linha da lista, do cabeçalho e dos controles.
pub const CONTROL_HEIGHT: f32 = 28.0;

const STRONG: &str = "strong";
const HEADING: &str = "heading";
const STRONG_NUMBER: &str = "strong-number";
const ICON: &str = "icon";

pub fn caption() -> FontId {
    FontId::proportional(12.0)
}

pub fn body() -> FontId {
    FontId::proportional(13.0)
}

pub fn emphasis() -> FontId {
    FontId::new(13.0, FontFamily::Name(STRONG.into()))
}

pub fn heading() -> FontId {
    FontId::new(22.0, FontFamily::Name(HEADING.into()))
}

pub fn number() -> FontId {
    FontId::monospace(12.0)
}

pub fn strong_number() -> FontId {
    FontId::new(12.0, FontFamily::Name(STRONG_NUMBER.into()))
}

pub fn icon(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON.into()))
}

/// Registra as fontes. Valem a partir do próximo passo do egui.
pub fn install_fonts(ctx: &Context) {
    const SCHIBSTED: &[u8] = include_bytes!("../../../assets/fontes/BricolageGrotesque.ttf");
    const SCHIBSTED_EXT: &[u8] =
        include_bytes!("../../../assets/fontes/BricolageGrotesque-ext.ttf");
    const INSTRUMENT: &[u8] = include_bytes!("../../../assets/fontes/InstrumentSans.ttf");
    const INSTRUMENT_EXT: &[u8] = include_bytes!("../../../assets/fontes/InstrumentSans-ext.ttf");
    const JETBRAINS: &[u8] = include_bytes!("../../../assets/fontes/JetBrainsMono-Regular.ttf");
    const JETBRAINS_500: &[u8] = include_bytes!("../../../assets/fontes/JetBrainsMono-Medium.ttf");
    const PHOSPHOR: &[u8] = include_bytes!("../../../assets/icones/Phosphor.ttf");

    let families = [
        (
            FontFamily::Proportional,
            400.0,
            vec![INSTRUMENT, INSTRUMENT_EXT],
        ),
        (
            FontFamily::Name(STRONG.into()),
            600.0,
            vec![INSTRUMENT, INSTRUMENT_EXT],
        ),
        (
            FontFamily::Name(HEADING.into()),
            600.0,
            vec![SCHIBSTED, SCHIBSTED_EXT],
        ),
        (FontFamily::Monospace, 400.0, vec![JETBRAINS]),
        (
            FontFamily::Name(STRONG_NUMBER.into()),
            500.0,
            vec![JETBRAINS_500],
        ),
        (FontFamily::Name(ICON.into()), 400.0, vec![PHOSPHOR]),
    ];
    // As fontes do egui ficam no fim da fila: cobrem cirílico, grego e símbolos no nome do torrent.
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, weight, files) in families {
        let mut names = Vec::new();
        for (index, file) in files.into_iter().enumerate() {
            let name = format!("{family}-{index}");
            let tweak = FontTweak {
                coords: VariationCoords::new([(b"wght", weight)]),
                ..Default::default()
            };
            let data = FontData::from_static(file).tweak(tweak);
            fonts.font_data.insert(name.clone(), Arc::new(data));
            names.push(name);
        }
        names.extend(fallback.iter().cloned());
        fonts.families.insert(family, names);
    }
    ctx.set_fonts(fonts);
}

/// Aplica o tema ao egui. A `Screen` só chama quando a escolha muda.
pub fn apply(ctx: &Context, theme: Theme, reduce_motion: bool) {
    let (egui_theme, mut visual) = match theme {
        Theme::Dark => (EguiTheme::Dark, Visuals::dark()),
        Theme::Light => (EguiTheme::Light, Visuals::light()),
    };
    apply_colors(&mut visual, tokens(theme));
    ctx.set_theme(egui_theme);
    ctx.all_styles_mut(|style| {
        visual.text_cursor.blink = !reduce_motion;
        style.visuals = visual.clone();
        apply_spacing(style);
        let defaults = Style::default();
        (style.animation_time, style.scroll_animation) = if reduce_motion {
            (0.0, ScrollAnimation::none())
        } else {
            (defaults.animation_time, defaults.scroll_animation)
        };
    });
}

fn apply_spacing(style: &mut Style) {
    style.text_styles = [
        (TextStyle::Small, caption()),
        (TextStyle::Body, body()),
        (TextStyle::Button, body()),
        (TextStyle::Monospace, number()),
        (TextStyle::Heading, heading()),
    ]
    .into();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.interact_size.y = CONTROL_HEIGHT;
    style.spacing.icon_width = 16.0;
    style.spacing.icon_width_inner = 10.0;
    style.spacing.icon_spacing = 8.0;
    style.spacing.scroll = ScrollStyle::solid();
    style.spacing.scroll.bar_inner_margin = 0.0;
    style.spacing.scroll.bar_width = 10.0;
    style.interaction.selectable_labels = false;
}

fn apply_colors(visual: &mut Visuals, tokens: &Tokens) {
    let control = |background, border| WidgetVisuals {
        bg_fill: background,
        weak_bg_fill: background,
        bg_stroke: Stroke::new(1.0, border),
        corner_radius: RADIUS,
        fg_stroke: Stroke::new(1.5, tokens.text),
        expansion: 0.0,
    };
    visual.widgets.noninteractive = control(tokens.surface, tokens.border);
    visual.widgets.inactive = control(tokens.surface, tokens.control_border);
    visual.widgets.hovered = control(tokens.surface_2, tokens.text_2);
    visual.widgets.active = control(tokens.surface_2, tokens.turquoise_text);
    visual.widgets.open = visual.widgets.hovered;
    visual.selection.bg_fill = tokens.turquoise.gamma_multiply(0.35);
    visual.selection.stroke = Stroke::new(2.0, tokens.turquoise_text);
    visual.weak_text_color = Some(tokens.text_2);
    visual.hyperlink_color = tokens.turquoise_text;
    visual.warn_fg_color = tokens.verifying;
    visual.error_fg_color = tokens.error;
    visual.extreme_bg_color = tokens.surface;
    visual.faint_bg_color = tokens.surface_2;
    visual.panel_fill = tokens.background;
    visual.window_fill = tokens.surface;
    visual.window_stroke = Stroke::new(1.0, tokens.control_border);
    visual.window_corner_radius = RADIUS;
    visual.menu_corner_radius = RADIUS;
    visual.window_shadow = Shadow::NONE;
    visual.popup_shadow = Shadow::NONE;
}

/// Margem interna de barra e diálogo.
pub fn margin(horizontal: i8, vertical: i8) -> Margin {
    Margin::symmetric(horizontal, vertical)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(color: Color32) -> f64 {
        let channel = |value: u8| {
            let value = f64::from(value) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
    }

    fn contrast(one: Color32, other: Color32) -> f64 {
        let (one, other) = (luminance(one), luminance(other));
        (one.max(other) + 0.05) / (one.min(other) + 0.05)
    }

    #[test]
    fn contrast_math_matches_the_wcag_extremes() {
        assert!((contrast(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        // #767676 sobre branco é o cinza mais claro que passa em AA.
        assert!((contrast(color(0x767676), Color32::WHITE) - 4.54).abs() < 0.01);
    }

    #[test]
    fn text_passes_4_5_and_control_focus_and_water_pass_3() {
        for theme in [Theme::Dark, Theme::Light] {
            let colors = tokens(theme);
            let backgrounds = [colors.background, colors.surface, colors.surface_2];
            let texts = [
                colors.text,
                colors.text_2,
                colors.turquoise_text,
                colors.seeding,
                colors.verifying,
                colors.error,
            ];
            let mut pairs = vec![(colors.on_turquoise, colors.turquoise, 4.5)];
            for background in backgrounds {
                pairs.extend(texts.map(|text| (text, background, 4.5)));
                pairs.push((colors.control_border, background, 3.0));
            }
            // A água precisa se separar do canal seco em qualquer estado.
            let waters = [
                colors.turquoise,
                colors.text_2,
                colors.seeding,
                colors.verifying,
                colors.error,
            ];
            pairs.extend(waters.map(|water| (water, colors.track, 3.0)));
            for (foreground, background, minimum) in pairs {
                let ratio = contrast(foreground, background);
                assert!(
                    ratio >= minimum,
                    "{theme:?}: {foreground:?} on {background:?} is {ratio:.2}, minimum {minimum}"
                );
            }
        }
    }
}
