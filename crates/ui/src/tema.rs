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
    pub fundo: Color32,
    pub superficie: Color32,
    /// Seleção e cabeçalho: o pior caso de contraste.
    pub superficie_2: Color32,
    /// Divisória. Não carrega informação.
    pub borda: Color32,
    pub borda_controle: Color32,
    pub texto: Color32,
    pub texto_2: Color32,
    /// Água que chegou e botão principal.
    pub turquesa: Color32,
    pub sobre_turquesa: Color32,
    /// Foco e número em destaque.
    pub turquesa_texto: Color32,
    /// Trecho do canal que ainda está seco.
    pub canal: Color32,
    pub semeando: Color32,
    pub verificando: Color32,
    pub error: Color32,
}

const fn cor(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

static ESCURO: Tokens = Tokens {
    fundo: cor(0x0F1317),
    superficie: cor(0x161B21),
    superficie_2: cor(0x1D242B),
    borda: cor(0x2A333C),
    borda_controle: cor(0x6E7E8A),
    texto: cor(0xE6EDF0),
    texto_2: cor(0x9AA7B0),
    turquesa: cor(0x2DD4BF),
    sobre_turquesa: cor(0x06211E),
    turquesa_texto: cor(0x2DD4BF),
    canal: cor(0x2A333C),
    semeando: cor(0x7DD3FC),
    verificando: cor(0xF2C14E),
    error: cor(0xFF8A80),
};

static CLARO: Tokens = Tokens {
    fundo: cor(0xF6F7F8),
    superficie: cor(0xFFFFFF),
    superficie_2: cor(0xE6EBEE),
    borda: cor(0xD5DADF),
    borda_controle: cor(0x6B7781),
    texto: cor(0x14181C),
    texto_2: cor(0x55616B),
    turquesa: cor(0x0F766E),
    sobre_turquesa: cor(0xFFFFFF),
    turquesa_texto: cor(0x0D6B64),
    canal: cor(0xD5DADF),
    semeando: cor(0x075985),
    verificando: cor(0x7A4D00),
    error: cor(0xB42318),
};

pub fn tokens(theme: Theme) -> &'static Tokens {
    match theme {
        Theme::Dark => &ESCURO,
        Theme::Light => &CLARO,
    }
}

/// Escurece a janela atrás de um diálogo, nos dois temas.
pub const CORTINA: Color32 = Color32::from_black_alpha(115);
pub const RAIO: CornerRadius = CornerRadius::same(4);
/// Altura de linha da lista, do cabeçalho e dos controles.
pub const ALTURA: f32 = 28.0;

const FORTE: &str = "forte";
const TITULO: &str = "titulo";
const NUMERO_FORTE: &str = "numero-forte";
const ICONE: &str = "icone";

pub fn legenda() -> FontId {
    FontId::proportional(12.0)
}

pub fn corpo() -> FontId {
    FontId::proportional(13.0)
}

pub fn enfase() -> FontId {
    FontId::new(13.0, FontFamily::Name(FORTE.into()))
}

pub fn titulo() -> FontId {
    FontId::new(22.0, FontFamily::Name(TITULO.into()))
}

pub fn numero() -> FontId {
    FontId::monospace(12.0)
}

pub fn numero_forte() -> FontId {
    FontId::new(12.0, FontFamily::Name(NUMERO_FORTE.into()))
}

pub fn icone(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONE.into()))
}

/// Registra as fontes. Valem a partir do próximo passo do egui.
pub fn instalar_fontes(contexto: &Context) {
    const BRICOLAGE: &[u8] = include_bytes!("../../../assets/fontes/BricolageGrotesque.ttf");
    const BRICOLAGE_EXT: &[u8] =
        include_bytes!("../../../assets/fontes/BricolageGrotesque-ext.ttf");
    const INSTRUMENT: &[u8] = include_bytes!("../../../assets/fontes/InstrumentSans.ttf");
    const INSTRUMENT_EXT: &[u8] = include_bytes!("../../../assets/fontes/InstrumentSans-ext.ttf");
    const JETBRAINS: &[u8] = include_bytes!("../../../assets/fontes/JetBrainsMono-Regular.ttf");
    const JETBRAINS_500: &[u8] = include_bytes!("../../../assets/fontes/JetBrainsMono-Medium.ttf");
    const PHOSPHOR: &[u8] = include_bytes!("../../../assets/icones/Phosphor.ttf");

    let familias = [
        (
            FontFamily::Proportional,
            400.0,
            vec![INSTRUMENT, INSTRUMENT_EXT],
        ),
        (
            FontFamily::Name(FORTE.into()),
            600.0,
            vec![INSTRUMENT, INSTRUMENT_EXT],
        ),
        (
            FontFamily::Name(TITULO.into()),
            600.0,
            vec![BRICOLAGE, BRICOLAGE_EXT],
        ),
        (FontFamily::Monospace, 400.0, vec![JETBRAINS]),
        (
            FontFamily::Name(NUMERO_FORTE.into()),
            500.0,
            vec![JETBRAINS_500],
        ),
        (FontFamily::Name(ICONE.into()), 400.0, vec![PHOSPHOR]),
    ];
    // As fontes do egui ficam no fim da fila: cobrem cirílico, grego e símbolos no nome do torrent.
    let mut fontes = FontDefinitions::default();
    let reserva = fontes
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (familia, peso, files) in familias {
        let mut nomes = Vec::new();
        for (index, arquivo) in files.into_iter().enumerate() {
            let name = format!("{familia}-{index}");
            let ajuste = FontTweak {
                coords: VariationCoords::new([(b"wght", peso)]),
                ..Default::default()
            };
            let dados = FontData::from_static(arquivo).tweak(ajuste);
            fontes.font_data.insert(name.clone(), Arc::new(dados));
            nomes.push(name);
        }
        nomes.extend(reserva.iter().cloned());
        fontes.families.insert(familia, nomes);
    }
    contexto.set_fonts(fontes);
}

/// Aplica o tema ao egui. A `Tela` só chama quando a escolha muda.
pub fn aplicar(contexto: &Context, theme: Theme, reduce_motion: bool) {
    let (egui_tema, mut visual) = match theme {
        Theme::Dark => (EguiTheme::Dark, Visuals::dark()),
        Theme::Light => (EguiTheme::Light, Visuals::light()),
    };
    vestir(&mut visual, tokens(theme));
    contexto.set_theme(egui_tema);
    contexto.all_styles_mut(|estilo| {
        visual.text_cursor.blink = !reduce_motion;
        estilo.visuals = visual.clone();
        medidas(estilo);
        let padrao = Style::default();
        (estilo.animation_time, estilo.scroll_animation) = if reduce_motion {
            (0.0, ScrollAnimation::none())
        } else {
            (padrao.animation_time, padrao.scroll_animation)
        };
    });
}

fn medidas(estilo: &mut Style) {
    estilo.text_styles = [
        (TextStyle::Small, legenda()),
        (TextStyle::Body, corpo()),
        (TextStyle::Button, corpo()),
        (TextStyle::Monospace, numero()),
        (TextStyle::Heading, titulo()),
    ]
    .into();
    estilo.spacing.item_spacing = Vec2::new(8.0, 8.0);
    estilo.spacing.interact_size.y = ALTURA;
    estilo.spacing.icon_width = 16.0;
    estilo.spacing.icon_width_inner = 10.0;
    estilo.spacing.icon_spacing = 8.0;
    estilo.spacing.scroll = ScrollStyle::solid();
    estilo.spacing.scroll.bar_inner_margin = 0.0;
    estilo.spacing.scroll.bar_width = 10.0;
    estilo.interaction.selectable_labels = false;
}

fn vestir(visual: &mut Visuals, tokens: &Tokens) {
    let controle = |fundo, borda| WidgetVisuals {
        bg_fill: fundo,
        weak_bg_fill: fundo,
        bg_stroke: Stroke::new(1.0, borda),
        corner_radius: RAIO,
        fg_stroke: Stroke::new(1.5, tokens.texto),
        expansion: 0.0,
    };
    visual.widgets.noninteractive = controle(tokens.superficie, tokens.borda);
    visual.widgets.inactive = controle(tokens.superficie, tokens.borda_controle);
    visual.widgets.hovered = controle(tokens.superficie_2, tokens.texto_2);
    visual.widgets.active = controle(tokens.superficie_2, tokens.turquesa_texto);
    visual.widgets.open = visual.widgets.hovered;
    visual.selection.bg_fill = tokens.turquesa.gamma_multiply(0.35);
    visual.selection.stroke = Stroke::new(2.0, tokens.turquesa_texto);
    visual.weak_text_color = Some(tokens.texto_2);
    visual.hyperlink_color = tokens.turquesa_texto;
    visual.warn_fg_color = tokens.verificando;
    visual.error_fg_color = tokens.error;
    visual.extreme_bg_color = tokens.superficie;
    visual.faint_bg_color = tokens.superficie_2;
    visual.panel_fill = tokens.fundo;
    visual.window_fill = tokens.superficie;
    visual.window_stroke = Stroke::new(1.0, tokens.borda_controle);
    visual.window_corner_radius = RAIO;
    visual.menu_corner_radius = RAIO;
    visual.window_shadow = Shadow::NONE;
    visual.popup_shadow = Shadow::NONE;
}

/// Margem interna de barra e diálogo.
pub fn margem(horizontal: i8, vertical: i8) -> Margin {
    Margin::symmetric(horizontal, vertical)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminancia(cor: Color32) -> f64 {
        let canal = |valor: u8| {
            let valor = f64::from(valor) / 255.0;
            if valor <= 0.04045 {
                valor / 12.92
            } else {
                ((valor + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * canal(cor.r()) + 0.7152 * canal(cor.g()) + 0.0722 * canal(cor.b())
    }

    fn contraste(uma: Color32, outra: Color32) -> f64 {
        let (uma, outra) = (luminancia(uma), luminancia(outra));
        (uma.max(outra) + 0.05) / (uma.min(outra) + 0.05)
    }

    #[test]
    fn a_conta_do_contraste_bate_com_os_extremos_da_wcag() {
        assert!((contraste(Color32::BLACK, Color32::WHITE) - 21.0).abs() < 0.01);
        // #767676 sobre branco é o cinza mais claro que passa em AA.
        assert!((contraste(cor(0x767676), Color32::WHITE) - 4.54).abs() < 0.01);
    }

    #[test]
    fn texto_passa_de_4_5_e_controle_foco_e_agua_passam_de_3() {
        for theme in [Theme::Dark, Theme::Light] {
            let cores = tokens(theme);
            let fundos = [cores.fundo, cores.superficie, cores.superficie_2];
            let textos = [
                cores.texto,
                cores.texto_2,
                cores.turquesa_texto,
                cores.semeando,
                cores.verificando,
                cores.error,
            ];
            let mut pairs = vec![(cores.sobre_turquesa, cores.turquesa, 4.5)];
            for fundo in fundos {
                pairs.extend(textos.map(|texto| (texto, fundo, 4.5)));
                pairs.push((cores.borda_controle, fundo, 3.0));
            }
            // A água precisa se separar do canal seco em qualquer estado.
            let aguas = [
                cores.turquesa,
                cores.texto_2,
                cores.semeando,
                cores.verificando,
                cores.error,
            ];
            pairs.extend(aguas.map(|agua| (agua, cores.canal, 3.0)));
            for (frente, fundo, minimo) in pairs {
                let razao = contraste(frente, fundo);
                assert!(
                    razao >= minimo,
                    "{theme:?}: {frente:?} sobre {fundo:?} dá {razao:.2}, mínimo {minimo}"
                );
            }
        }
    }
}
