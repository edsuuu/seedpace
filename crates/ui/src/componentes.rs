//! Peças da interface. Todas têm nome acessível, anel de foco e estado desligado visível.

use egui::{
    Align, Align2, Color32, EventFilter, FontId, Galley, Id, Key, Layout, Modifiers, Rect,
    Response, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, Vec2, WidgetInfo, accesskit,
    accesskit::Role, pos2, scroll_area::ScrollAreaOutput,
};

use crate::{
    icons,
    theme::{self, CONTROL_HEIGHT, RADIUS, Tokens},
};

const ICONE: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Peso {
    /// A ação da vez. Uma por área.
    Principal,
    Comum,
    /// Sem contorno, para barras.
    Discreto,
}

/// Botão com ícone. `text` é o nome acessível mesmo quando `so_icone` o esconde.
pub fn botao(
    ui: &mut Ui,
    tokens: &Tokens,
    peso: Peso,
    icon: char,
    text: &str,
    so_icone: bool,
) -> Response {
    let ativo = ui.is_enabled();
    let frente = match peso {
        Peso::Principal if ativo => tokens.on_turquoise,
        _ if ativo => tokens.text,
        _ => tokens.text_2.gamma_multiply(0.6),
    };
    let rotulo = (!so_icone).then(|| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), theme::emphasis(), frente)
    });
    let largura = rotulo.as_ref().map_or(CONTROL_HEIGHT, |rotulo| {
        8.0 + ICONE + 6.0 + rotulo.size().x + 12.0
    });
    let (area, resposta) =
        ui.allocate_exact_size(Vec2::new(largura, CONTROL_HEIGHT), Sense::click());
    resposta.widget_info(|| WidgetInfo::labeled(Role::Button, ativo, text));

    let tocado = resposta.hovered() || resposta.has_focus();
    let apertado = resposta.is_pointer_button_down_on();
    let (background, border) = match peso {
        _ if !ativo && peso == Peso::Discreto => (Color32::TRANSPARENT, Color32::TRANSPARENT),
        _ if !ativo => (tokens.surface, tokens.border),
        Peso::Principal if apertado => {
            let background = tokens.turquoise.lerp_to_gamma(tokens.background, 0.2);
            (background, background)
        }
        Peso::Principal if tocado => {
            let background = tokens.turquoise.lerp_to_gamma(tokens.text, 0.15);
            (background, background)
        }
        Peso::Principal => (tokens.turquoise, tokens.turquoise),
        _ if apertado => (tokens.border, tokens.control_border),
        Peso::Comum if tocado => (tokens.surface_2, tokens.text_2),
        Peso::Comum => (tokens.surface, tokens.control_border),
        Peso::Discreto if tocado => (tokens.surface_2, Color32::TRANSPARENT),
        Peso::Discreto => (Color32::TRANSPARENT, Color32::TRANSPARENT),
    };
    ui.painter().rect(
        area,
        RADIUS,
        background,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let meio_do_icone = match rotulo {
        Some(_) => area.left() + 8.0 + ICONE / 2.0,
        None => area.center().x,
    };
    desenhar_icone(ui, pos2(meio_do_icone, area.center().y), icon, frente);
    if let Some(rotulo) = rotulo {
        let x = area.left() + 8.0 + ICONE + 6.0;
        texto_centrado(ui, x, area, rotulo, frente);
    }
    foco_por_fora(ui, tokens, &resposta);
    if so_icone {
        return resposta.on_hover_text(text);
    }
    resposta
}

/// Item da lateral: um estado e quantos torrents estão nele.
pub fn aba(
    ui: &mut Ui,
    tokens: &Tokens,
    (icon, cor): (char, Color32),
    text: &str,
    quantos: usize,
    escolhida: bool,
    so_icone: bool,
) -> Response {
    let (area, resposta) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), CONTROL_HEIGHT),
        Sense::click(),
    );
    resposta.widget_info(|| {
        WidgetInfo::labeled(Role::Tab, ui.is_enabled(), format!("{text}, {quantos}"))
    });
    ui.ctx()
        .accesskit_node_builder(resposta.id, |no| no.set_selected(escolhida));

    if escolhida || resposta.hovered() {
        ui.painter().rect_filled(area, RADIUS, tokens.surface_2);
    }
    if escolhida {
        let marca = Rect::from_min_size(area.min, Vec2::new(3.0, CONTROL_HEIGHT));
        ui.painter()
            .rect_filled(marca.shrink2(Vec2::new(0.0, 6.0)), 1.0, tokens.turquoise);
    }
    let vazia = quantos == 0 && !escolhida;
    let frente = if vazia { tokens.text_2 } else { tokens.text };
    let cor = if vazia { tokens.text_2 } else { cor };
    let (x_do_icone, sobra) = if so_icone { (15.0, 5.0) } else { (20.0, 8.0) };
    let centro = pos2(area.left() + x_do_icone, area.center().y);
    desenhar_icone(ui, centro, icon, cor);
    // A coluna estreita some com o nome e abrevia a conta, que continua inteira na dica.
    let conta = match quantos {
        1000.. if so_icone => format!("{}k", quantos / 1000),
        _ => quantos.to_string(),
    };
    ui.painter().text(
        pos2(area.right() - sobra, area.center().y),
        Align2::RIGHT_CENTER,
        conta,
        theme::number(),
        if vazia { tokens.text_2 } else { tokens.text },
    );
    if !so_icone {
        let fonte = if escolhida {
            theme::emphasis()
        } else {
            theme::body()
        };
        let rotulo = ui.painter().layout_no_wrap(text.to_owned(), fonte, frente);
        texto_centrado(ui, area.left() + 36.0, area, rotulo, frente);
    }
    foco(ui, tokens, &resposta);
    if so_icone {
        return resposta.on_hover_text(format!("{text}: {quantos}"));
    }
    resposta
}

/// Campo do filtro: com ícone e, quando há texto, o botão de limpar.
pub fn campo(
    ui: &mut Ui,
    tokens: &Tokens,
    id: Id,
    icon: char,
    name: &str,
    text: &mut String,
    largura: f32,
) -> Response {
    let (area, _) = ui.allocate_exact_size(Vec2::new(largura, CONTROL_HEIGHT), Sense::hover());
    let com_texto = !text.is_empty();
    let limpar = Rect::from_min_max(pos2(area.right() - CONTROL_HEIGHT, area.top()), area.max);
    let mut miolo = area;
    miolo.min.x += 28.0;
    miolo.max.x -= if com_texto { CONTROL_HEIGHT } else { 8.0 };

    moldura_do_campo(ui, tokens, id, area);
    desenhar_icone(
        ui,
        pos2(area.left() + 16.0, area.center().y),
        icon,
        tokens.text_2,
    );
    let resposta = texto_do_campo(ui, tokens, id, miolo, (name, name), text);
    if com_texto {
        let resposta_limpar = ui.interact(limpar, id.with("limpar"), Sense::click());
        resposta_limpar.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Limpar filtro"));
        let cor = if resposta_limpar.hovered() {
            tokens.text
        } else {
            tokens.text_2
        };
        desenhar_icone(ui, limpar.center(), icons::CLEAR, cor);
        foco(ui, tokens, &resposta_limpar);
        if resposta_limpar.clicked() {
            text.clear();
            resposta.request_focus();
        }
    }
    resposta
}

/// Campo de formulário. `name` é o que o leitor de tela diz; `dica` aparece enquanto está vazio.
pub fn entrada(
    ui: &mut Ui,
    tokens: &Tokens,
    name: &str,
    dica: &str,
    text: &mut String,
    largura: f32,
) -> Response {
    let id = ui.unique_id().with(name);
    let (area, _) = ui.allocate_exact_size(Vec2::new(largura, CONTROL_HEIGHT), Sense::hover());
    moldura_do_campo(ui, tokens, id, area);
    let miolo = area.shrink2(Vec2::new(8.0, 0.0));
    texto_do_campo(ui, tokens, id, miolo, (name, dica), text)
}

fn moldura_do_campo(ui: &Ui, tokens: &Tokens, id: Id, area: Rect) {
    let border = if ui.memory(|memoria| memoria.has_focus(id)) {
        Stroke::new(2.0, tokens.turquoise_text)
    } else {
        Stroke::new(1.0, tokens.control_border)
    };
    ui.painter()
        .rect(area, RADIUS, tokens.surface, border, StrokeKind::Inside);
}

fn texto_do_campo(
    ui: &mut Ui,
    tokens: &Tokens,
    id: Id,
    miolo: Rect,
    (name, dica): (&str, &str),
    text: &mut String,
) -> Response {
    // Num filho, para o cursor de quem chamou não parar na borda de dentro do campo.
    ui.new_child(egui::UiBuilder::new().max_rect(miolo))
        .put(
            miolo,
            TextEdit::singleline(text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(0)
                .font(theme::body())
                .text_color(tokens.text)
                .hint_text(egui::RichText::new(dica).color(tokens.text_2))
                .align(Align2::LEFT_CENTER)
                .min_size(miolo.size())
                .desired_width(miolo.width()),
        )
        .accessible_name(name)
}

/// Grupo encostado à direita, desenhado na ordem de leitura. Num `right_to_left` puro o Tab andaria
/// de trás para a frente. A largura só se conhece depois de desenhar.
pub fn em_ordem<R>(ui: &mut Ui, conteudo: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.unique_id().with("em ordem");
    let largura = ui.data(|dados| dados.get_temp(id)).unwrap_or(0.0);
    let em_linha = Layout::left_to_right(Align::Center);
    let saida = ui.allocate_ui_with_layout(Vec2::new(largura, CONTROL_HEIGHT), em_linha, conteudo);
    let usada = saida.response.rect.width();
    if usada != largura {
        ui.data_mut(|dados| dados.insert_temp(id, usada));
        ui.ctx().request_discard("largura do grupo");
    }
    saida.inner
}

/// Área que rola também pelo teclado: com só texto dentro, o Tab não teria onde parar.
/// `linha` é quanto cada seta anda; `mostrar` recebe a área pronta e põe o conteúdo nela.
pub fn rolavel(
    ui: &mut Ui,
    tokens: &Tokens,
    name: &str,
    (altura, linha): (f32, f32),
    mostrar: impl FnOnce(&mut Ui, ScrollArea) -> ScrollAreaOutput<()>,
) {
    let id = ui.unique_id().with(name);
    let mut area = ScrollArea::vertical()
        .id_salt(name)
        .max_height(altura)
        .auto_shrink([false, true]);
    if let Some(novo) = ui.data_mut(|dados| dados.remove_temp(id)) {
        area = area.vertical_scroll_offset(novo);
    }
    let saida = mostrar(ui, area);
    let pagina = saida.inner_rect.height();
    let fim = saida.content_size.y - pagina;
    // O que cabe inteiro não precisa de mais uma parada do Tab.
    if fim <= 0.5 {
        return;
    }
    let resposta = ui.interact(saida.inner_rect, id, Sense::focusable_noninteractive());
    resposta.widget_info(|| WidgetInfo::labeled(Role::ScrollView, ui.is_enabled(), name));
    foco_por_fora(ui, tokens, &resposta);
    if !resposta.has_focus() {
        return;
    }
    // Sem isto, seta para cima e para baixo trocariam de controle.
    let setas = EventFilter {
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|memoria| memoria.set_focus_lock_filter(id, setas));
    let antes = saida.state.clamped_offset().y;
    let mut novo = antes;
    ui.input_mut(|entrada| {
        for (tecla, passo) in [
            (Key::ArrowUp, -linha),
            (Key::ArrowDown, linha),
            (Key::PageUp, -pagina),
            (Key::PageDown, pagina),
            (Key::Home, -fim),
            (Key::End, fim),
        ] {
            let vezes = entrada.count_and_consume_key(Modifiers::NONE, tecla);
            novo = (novo + passo * vezes as f32).clamp(0.0, fim);
        }
    });
    if novo != antes {
        ui.data_mut(|dados| dados.insert_temp(id, novo));
        ui.ctx().request_repaint();
    }
}

pub fn caixa(ui: &mut Ui, tokens: &Tokens, marcada: &mut bool, text: &str) -> Response {
    let resposta = ui.checkbox(marcada, text);
    foco_por_fora(ui, tokens, &resposta);
    resposta
}

/// Mensagem que apareceu sozinha: o leitor de tela anuncia sem a pessoa ir até ela.
/// Clicar (ou Enter) abre os avisos por inteiro, porque a barra corta o que não cabe.
pub fn aviso(ui: &mut Ui, tokens: &Tokens, text: &str) -> Response {
    let linha = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (area, resposta) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    resposta.widget_info(|| WidgetInfo::labeled(Role::Alert, true, &linha));
    ui.ctx().accesskit_node_builder(resposta.id, |no| {
        no.set_live(accesskit::Live::Assertive);
    });
    let recorte = texto_cortado(
        ui,
        &linha,
        theme::body(),
        tokens.error,
        area.width() - ICONE - 6.0,
    );
    let x = area.right() - recorte.size().x;
    desenhar_icone(
        ui,
        pos2(x - 6.0 - ICONE / 2.0, area.center().y),
        icons::ALERT,
        tokens.error,
    );
    texto_centrado(ui, x, area, recorte, tokens.error);
    foco(ui, tokens, &resposta);
    resposta.on_hover_text(text)
}

/// Anel de foco por dentro, para o que encosta na borda da área e seria cortado.
pub fn foco(ui: &Ui, tokens: &Tokens, resposta: &Response) {
    anel(ui, tokens, resposta, resposta.rect);
}

/// Anel de foco solto do botão: por cima do turquesa ele não apareceria.
pub fn foco_por_fora(ui: &Ui, tokens: &Tokens, resposta: &Response) {
    anel(ui, tokens, resposta, resposta.rect.expand(3.0));
}

fn anel(ui: &Ui, tokens: &Tokens, resposta: &Response, area: Rect) {
    if resposta.has_focus() {
        let traco = Stroke::new(2.0, tokens.turquoise_text);
        ui.painter()
            .rect_stroke(area, RADIUS, traco, StrokeKind::Inside);
    }
}

pub fn desenhar_icone(ui: &Ui, centro: egui::Pos2, icon: char, cor: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(icon.to_string(), theme::icon(ICONE), cor);
    // Centra pelo desenho do ícone, não pela linha da fonte.
    let canto = centro - galley.mesh_bounds.center().to_vec2();
    ui.painter().galley(canto, galley, cor);
}

pub fn texto_centrado(ui: &Ui, x: f32, area: Rect, galley: std::sync::Arc<Galley>, cor: Color32) {
    let y = area.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(x, y), galley, cor);
}

/// Corta no meio: o começo diz o que é e o fim guarda a extensão e o número da parte.
pub fn texto_cortado(
    ui: &Ui,
    text: &str,
    fonte: FontId,
    cor: Color32,
    largura: f32,
) -> std::sync::Arc<Galley> {
    let pintor = ui.painter();
    let inteiro = pintor.layout_no_wrap(text.to_owned(), fonte.clone(), cor);
    if inteiro.size().x <= largura {
        return inteiro;
    }
    let larguras: Vec<f32> = inteiro
        .rows
        .iter()
        .flat_map(|linha| &linha.glyphs)
        .map(|glifo| glifo.advance_width)
        .collect();
    let letras: Vec<char> = text.chars().collect();
    let reticencias = pintor
        .layout_no_wrap("…".to_owned(), fonte.clone(), cor)
        .size()
        .x;
    let (inicio, fim) = corte(&larguras, largura - reticencias);
    let inicio: String = letras.iter().take(inicio).collect();
    let fim: String = letras
        .iter()
        .skip(letras.len().saturating_sub(fim))
        .collect();
    pintor.layout_no_wrap(
        format!("{}…{}", inicio.trim_end(), fim.trim_start()),
        fonte,
        cor,
    )
}

/// Quantas letras ficam de cada lado das reticências.
fn corte(larguras: &[f32], disponivel: f32) -> (usize, usize) {
    let (mut inicio, mut fim) = (0, 0);
    let (mut usado_no_inicio, mut usado_no_fim) = (0.0, 0.0);
    while inicio + fim < larguras.len() {
        // Três quintos no começo, que é onde os nomes diferem.
        let pelo_inicio = usado_no_inicio * 2.0 <= usado_no_fim * 3.0;
        let proxima = if pelo_inicio {
            larguras[inicio]
        } else {
            larguras[larguras.len() - 1 - fim]
        };
        if usado_no_inicio + usado_no_fim + proxima > disponivel {
            break;
        }
        if pelo_inicio {
            inicio += 1;
            usado_no_inicio += proxima;
        } else {
            fim += 1;
            usado_no_fim += proxima;
        }
    }
    (inicio, fim)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corte_nunca_passa_da_largura_e_deixa_os_dois_lados() {
        let larguras = vec![6.0; 100];
        let (inicio, fim) = corte(&larguras, 120.0);
        assert_eq!((inicio, fim), (12, 8));
        assert_eq!(corte(&larguras, 0.0), (0, 0));
        assert_eq!(corte(&larguras, -5.0), (0, 0));
        assert_eq!(corte(&[], 50.0), (0, 0));
    }
}
