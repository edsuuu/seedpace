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

const ICON_SIZE: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Emphasis {
    /// A ação da vez. Uma por área.
    Primary,
    Regular,
    /// Sem contorno, para barras.
    Subtle,
}

/// Botão com ícone. `text` é o nome acessível mesmo quando `icon_only` o esconde.
pub fn button(
    ui: &mut Ui,
    tokens: &Tokens,
    emphasis: Emphasis,
    icon: char,
    text: &str,
    icon_only: bool,
) -> Response {
    let enabled = ui.is_enabled();
    let foreground = match emphasis {
        Emphasis::Primary if enabled => tokens.on_turquoise,
        _ if enabled => tokens.text,
        _ => tokens.text_2.gamma_multiply(0.6),
    };
    let label = (!icon_only).then(|| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), theme::emphasis(), foreground)
    });
    let width = label.as_ref().map_or(CONTROL_HEIGHT, |label| {
        8.0 + ICON_SIZE + 6.0 + label.size().x + 12.0
    });
    let (area, response) = ui.allocate_exact_size(Vec2::new(width, CONTROL_HEIGHT), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, text));

    let hot = response.hovered() || response.has_focus();
    let pressed = response.is_pointer_button_down_on();
    let (background, border) = match emphasis {
        _ if !enabled && emphasis == Emphasis::Subtle => {
            (Color32::TRANSPARENT, Color32::TRANSPARENT)
        }
        _ if !enabled => (tokens.surface, tokens.border),
        Emphasis::Primary if pressed => {
            let background = tokens.turquoise.lerp_to_gamma(tokens.background, 0.2);
            (background, background)
        }
        Emphasis::Primary if hot => {
            let background = tokens.turquoise.lerp_to_gamma(tokens.text, 0.15);
            (background, background)
        }
        Emphasis::Primary => (tokens.turquoise, tokens.turquoise),
        _ if pressed => (tokens.border, tokens.control_border),
        Emphasis::Regular if hot => (tokens.surface_2, tokens.text_2),
        Emphasis::Regular => (tokens.surface, tokens.control_border),
        Emphasis::Subtle if hot => (tokens.surface_2, Color32::TRANSPARENT),
        Emphasis::Subtle => (Color32::TRANSPARENT, Color32::TRANSPARENT),
    };
    ui.painter().rect(
        area,
        RADIUS,
        background,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    let icon_center = match label {
        Some(_) => area.left() + 8.0 + ICON_SIZE / 2.0,
        None => area.center().x,
    };
    draw_icon(ui, pos2(icon_center, area.center().y), icon, foreground);
    if let Some(label) = label {
        let x = area.left() + 8.0 + ICON_SIZE + 6.0;
        centered_text(ui, x, area, label, foreground);
    }
    outer_focus_ring(ui, tokens, &response);
    if icon_only {
        return response.on_hover_text(text);
    }
    response
}

/// Item da lateral: um estado e quantos torrents estão nele.
pub fn tab(
    ui: &mut Ui,
    tokens: &Tokens,
    (icon, color): (char, Color32),
    text: &str,
    count: usize,
    selected: bool,
    icon_only: bool,
) -> Response {
    let (area, response) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), CONTROL_HEIGHT),
        Sense::click(),
    );
    response.widget_info(|| {
        WidgetInfo::labeled(Role::Tab, ui.is_enabled(), format!("{text}, {count}"))
    });
    ui.ctx()
        .accesskit_node_builder(response.id, |node| node.set_selected(selected));

    if selected || response.hovered() {
        ui.painter().rect_filled(area, RADIUS, tokens.surface_2);
    }
    if selected {
        let mark = Rect::from_min_size(area.min, Vec2::new(3.0, CONTROL_HEIGHT));
        ui.painter()
            .rect_filled(mark.shrink2(Vec2::new(0.0, 6.0)), 1.0, tokens.turquoise);
    }
    let empty = count == 0 && !selected;
    let foreground = if empty { tokens.text_2 } else { tokens.text };
    let color = if empty { tokens.text_2 } else { color };
    let (icon_x, right_margin) = if icon_only { (15.0, 5.0) } else { (20.0, 8.0) };
    let center = pos2(area.left() + icon_x, area.center().y);
    draw_icon(ui, center, icon, color);
    // A coluna estreita some com o nome e abrevia a conta, que continua inteira na dica.
    let count_text = match count {
        1000.. if icon_only => format!("{}k", count / 1000),
        _ => count.to_string(),
    };
    ui.painter().text(
        pos2(area.right() - right_margin, area.center().y),
        Align2::RIGHT_CENTER,
        count_text,
        theme::number(),
        if empty { tokens.text_2 } else { tokens.text },
    );
    if !icon_only {
        let font = if selected {
            theme::emphasis()
        } else {
            theme::body()
        };
        let label = ui
            .painter()
            .layout_no_wrap(text.to_owned(), font, foreground);
        centered_text(ui, area.left() + 36.0, area, label, foreground);
    }
    focus_ring(ui, tokens, &response);
    if icon_only {
        return response.on_hover_text(format!("{text}: {count}"));
    }
    response
}

/// Campo do filtro: com ícone e, quando há texto, o botão de limpar.
pub fn filter_input(
    ui: &mut Ui,
    tokens: &Tokens,
    id: Id,
    icon: char,
    name: &str,
    text: &mut String,
    width: f32,
) -> Response {
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, CONTROL_HEIGHT), Sense::hover());
    let has_text = !text.is_empty();
    let clear = Rect::from_min_max(pos2(area.right() - CONTROL_HEIGHT, area.top()), area.max);
    let mut inner_area = area;
    inner_area.min.x += 28.0;
    inner_area.max.x -= if has_text { CONTROL_HEIGHT } else { 8.0 };

    input_frame(ui, tokens, id, area);
    draw_icon(
        ui,
        pos2(area.left() + 16.0, area.center().y),
        icon,
        tokens.text_2,
    );
    let response = input_text(ui, tokens, id, inner_area, (name, name), text);
    if has_text {
        let clear_response = ui.interact(clear, id.with("clear"), Sense::click());
        clear_response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Limpar filtro"));
        let color = if clear_response.hovered() {
            tokens.text
        } else {
            tokens.text_2
        };
        draw_icon(ui, clear.center(), icons::CLEAR, color);
        focus_ring(ui, tokens, &clear_response);
        if clear_response.clicked() {
            text.clear();
            response.request_focus();
        }
    }
    response
}

/// Campo de formulário. `name` é o que o leitor de tela diz; `hint` aparece enquanto está vazio.
pub fn text_input(
    ui: &mut Ui,
    tokens: &Tokens,
    name: &str,
    hint: &str,
    text: &mut String,
    width: f32,
) -> Response {
    let id = ui.unique_id().with(name);
    let (area, _) = ui.allocate_exact_size(Vec2::new(width, CONTROL_HEIGHT), Sense::hover());
    input_frame(ui, tokens, id, area);
    let inner_area = area.shrink2(Vec2::new(8.0, 0.0));
    input_text(ui, tokens, id, inner_area, (name, hint), text)
}

fn input_frame(ui: &Ui, tokens: &Tokens, id: Id, area: Rect) {
    let border = if ui.memory(|memory| memory.has_focus(id)) {
        Stroke::new(2.0, tokens.turquoise_text)
    } else {
        Stroke::new(1.0, tokens.control_border)
    };
    ui.painter()
        .rect(area, RADIUS, tokens.surface, border, StrokeKind::Inside);
}

fn input_text(
    ui: &mut Ui,
    tokens: &Tokens,
    id: Id,
    inner_area: Rect,
    (name, hint): (&str, &str),
    text: &mut String,
) -> Response {
    // Num filho, para o cursor de quem chamou não parar na borda de dentro do campo.
    ui.new_child(egui::UiBuilder::new().max_rect(inner_area))
        .put(
            inner_area,
            TextEdit::singleline(text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(0)
                .font(theme::body())
                .text_color(tokens.text)
                .hint_text(egui::RichText::new(hint).color(tokens.text_2))
                .align(Align2::LEFT_CENTER)
                .min_size(inner_area.size())
                .desired_width(inner_area.width()),
        )
        .accessible_name(name)
}

/// Grupo encostado à direita, desenhado na ordem de leitura. Num `right_to_left` puro o Tab andaria
/// de trás para a frente. A largura só se conhece depois de desenhar.
pub fn in_order<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.unique_id().with("in-order");
    let width = ui.data(|data| data.get_temp(id)).unwrap_or(0.0);
    let in_line = Layout::left_to_right(Align::Center);
    let output = ui.allocate_ui_with_layout(Vec2::new(width, CONTROL_HEIGHT), in_line, content);
    let used = output.response.rect.width();
    if used != width {
        ui.data_mut(|data| data.insert_temp(id, used));
        ui.ctx().request_discard("group width");
    }
    output.inner
}

/// Área que rola também pelo teclado: com só texto dentro, o Tab não teria onde parar.
/// `line` é quanto cada seta anda; `show` recebe a área pronta e põe o conteúdo nela.
pub fn scrollable(
    ui: &mut Ui,
    tokens: &Tokens,
    name: &str,
    (height, line): (f32, f32),
    show: impl FnOnce(&mut Ui, ScrollArea) -> ScrollAreaOutput<()>,
) {
    let id = ui.unique_id().with(name);
    let mut area = ScrollArea::vertical()
        .id_salt(name)
        .max_height(height)
        .auto_shrink([false, true]);
    if let Some(new_offset) = ui.data_mut(|data| data.remove_temp(id)) {
        area = area.vertical_scroll_offset(new_offset);
    }
    let output = show(ui, area);
    let page = output.inner_rect.height();
    let end = output.content_size.y - page;
    // O que cabe inteiro não precisa de mais uma parada do Tab.
    if end <= 0.5 {
        return;
    }
    let response = ui.interact(output.inner_rect, id, Sense::focusable_noninteractive());
    response.widget_info(|| WidgetInfo::labeled(Role::ScrollView, ui.is_enabled(), name));
    outer_focus_ring(ui, tokens, &response);
    if !response.has_focus() {
        return;
    }
    // Sem isto, seta para cima e para baixo trocariam de controle.
    let arrows = EventFilter {
        vertical_arrows: true,
        ..Default::default()
    };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, arrows));
    let before = output.state.clamped_offset().y;
    let mut new_offset = before;
    ui.input_mut(|input| {
        for (key, step) in [
            (Key::ArrowUp, -line),
            (Key::ArrowDown, line),
            (Key::PageUp, -page),
            (Key::PageDown, page),
            (Key::Home, -end),
            (Key::End, end),
        ] {
            let times = input.count_and_consume_key(Modifiers::NONE, key);
            new_offset = (new_offset + step * times as f32).clamp(0.0, end);
        }
    });
    if new_offset != before {
        ui.data_mut(|data| data.insert_temp(id, new_offset));
        ui.ctx().request_repaint();
    }
}

pub fn checkbox(ui: &mut Ui, tokens: &Tokens, checked: &mut bool, text: &str) -> Response {
    let response = ui.checkbox(checked, text);
    outer_focus_ring(ui, tokens, &response);
    response
}

/// Mensagem que apareceu sozinha: o leitor de tela anuncia sem a pessoa ir até ela.
/// Clicar (ou Enter) abre os avisos por inteiro, porque a barra corta o que não cabe.
pub fn notice(ui: &mut Ui, tokens: &Tokens, text: &str) -> Response {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (area, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Alert, true, &line));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_live(accesskit::Live::Assertive);
    });
    let galley = truncated_text(
        ui,
        &line,
        theme::body(),
        tokens.error,
        area.width() - ICON_SIZE - 6.0,
    );
    let x = area.right() - galley.size().x;
    draw_icon(
        ui,
        pos2(x - 6.0 - ICON_SIZE / 2.0, area.center().y),
        icons::ALERT,
        tokens.error,
    );
    centered_text(ui, x, area, galley, tokens.error);
    focus_ring(ui, tokens, &response);
    response.on_hover_text(text)
}

/// Anel de foco por dentro, para o que encosta na borda da área e seria cortado.
pub fn focus_ring(ui: &Ui, tokens: &Tokens, response: &Response) {
    draw_ring(ui, tokens, response, response.rect);
}

/// Anel de foco solto do botão: por cima do turquesa ele não apareceria.
pub fn outer_focus_ring(ui: &Ui, tokens: &Tokens, response: &Response) {
    draw_ring(ui, tokens, response, response.rect.expand(3.0));
}

fn draw_ring(ui: &Ui, tokens: &Tokens, response: &Response, area: Rect) {
    if response.has_focus() {
        let stroke = Stroke::new(2.0, tokens.turquoise_text);
        ui.painter()
            .rect_stroke(area, RADIUS, stroke, StrokeKind::Inside);
    }
}

pub fn draw_icon(ui: &Ui, center: egui::Pos2, icon: char, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(icon.to_string(), theme::icon(ICON_SIZE), color);
    // Centra pelo desenho do ícone, não pela linha da fonte.
    let corner = center - galley.mesh_bounds.center().to_vec2();
    ui.painter().galley(corner, galley, color);
}

pub fn centered_text(ui: &Ui, x: f32, area: Rect, galley: std::sync::Arc<Galley>, color: Color32) {
    let y = area.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(x, y), galley, color);
}

/// Corta no meio: o começo diz o que é e o fim guarda a extensão e o número da parte.
pub fn truncated_text(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<Galley> {
    let painter = ui.painter();
    let full = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if full.size().x <= width {
        return full;
    }
    let widths: Vec<f32> = full
        .rows
        .iter()
        .flat_map(|line| &line.glyphs)
        .map(|glyph| glyph.advance_width)
        .collect();
    let letters: Vec<char> = text.chars().collect();
    let ellipsis = painter
        .layout_no_wrap("…".to_owned(), font.clone(), color)
        .size()
        .x;
    let (start, end) = cut_points(&widths, width - ellipsis);
    let start: String = letters.iter().take(start).collect();
    let end: String = letters
        .iter()
        .skip(letters.len().saturating_sub(end))
        .collect();
    painter.layout_no_wrap(
        format!("{}…{}", start.trim_end(), end.trim_start()),
        font,
        color,
    )
}

/// Quantas letras ficam de cada lado das reticências.
fn cut_points(widths: &[f32], available: f32) -> (usize, usize) {
    let (mut start, mut end) = (0, 0);
    let (mut used_at_start, mut used_at_end) = (0.0, 0.0);
    while start + end < widths.len() {
        // Três quintos no começo, que é onde os nomes diferem.
        let from_start = used_at_start * 2.0 <= used_at_end * 3.0;
        let next_width = if from_start {
            widths[start]
        } else {
            widths[widths.len() - 1 - end]
        };
        if used_at_start + used_at_end + next_width > available {
            break;
        }
        if from_start {
            start += 1;
            used_at_start += next_width;
        } else {
            end += 1;
            used_at_end += next_width;
        }
    }
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cut_never_exceeds_the_width_and_keeps_both_sides() {
        let widths = vec![6.0; 100];
        let (start, end) = cut_points(&widths, 120.0);
        assert_eq!((start, end), (12, 8));
        assert_eq!(cut_points(&widths, 0.0), (0, 0));
        assert_eq!(cut_points(&widths, -5.0), (0, 0));
        assert_eq!(cut_points(&[], 50.0), (0, 0));
    }
}
