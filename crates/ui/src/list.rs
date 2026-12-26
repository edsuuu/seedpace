//! Lista de torrents: colunas, ordem, seleção e desenho da linha.

use std::{
    cmp::{Ordering, Reverse},
    collections::HashSet,
    time::Duration,
};

use egui::{
    Color32, Rect, Response, Sense, Ui, Vec2, WidgetInfo,
    accesskit::{Role, SortDirection},
    pos2,
};
use seedpace_core::{Id, State, Summary, format};

use crate::{
    components, icons,
    piece_bar::{CELLS, PieceBars, cells},
    theme::{self, CONTROL_HEIGHT, Tokens},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Name,
    State,
    Pieces,
    Down,
    Up,
    Eta,
    Ratio,
    Size,
}

const COLUMNS: [Column; 8] = [
    Column::Name,
    Column::State,
    Column::Pieces,
    Column::Down,
    Column::Up,
    Column::Eta,
    Column::Ratio,
    Column::Size,
];

impl Column {
    fn title(self) -> &'static str {
        match self {
            Self::Name => "Nome",
            Self::State => "Estado",
            Self::Pieces => "Pedaços",
            Self::Down => "Descida",
            Self::Up => "Subida",
            Self::Eta => "Resta",
            Self::Ratio => "Ratio",
            Self::Size => "Tamanho",
        }
    }

    /// Número alinha à direita para as casas ficarem uma embaixo da outra.
    fn is_number(self) -> bool {
        !matches!(self, Self::Name | Self::State | Self::Pieces)
    }
}

/// Coluna e se é decrescente. Sem ordem escolhida, vale a da fila.
pub type SortOrder = Option<(Column, bool)>;

const NUMBER_WIDTH: f32 = 38.0;

/// Na janela mínima o estado longo é abreviado, para o nome do torrent caber.
fn is_narrow(area: Rect) -> bool {
    area.width() < 950.0
}

/// Onde cada coluna começa e termina. O nome fica com o que sobra.
fn slots(area: Rect) -> [Rect; 8] {
    let width = area.width();
    // Largura do canal em múltiplo das células, para cada uma cair em pontos inteiros.
    let (gap, state, points_per_cell) = match width {
        _ if is_narrow(area) => (10.0, 98.0, 2.0),
        ..1250.0 => (16.0, 146.0, 3.0),
        _ => (24.0, 146.0, 4.0),
    };
    let bar = CELLS as f32 * points_per_cell + 2.0;
    let fixed_widths = [0.0, state, bar + NUMBER_WIDTH, 88.0, 88.0, 82.0, 46.0, 74.0];
    let margin = 12.0;
    let used = fixed_widths.iter().sum::<f32>() + gap * 7.0 + margin * 2.0;
    let mut x = area.left() + margin;
    let mut slots = [area; 8];
    for (slot, fixed) in slots.iter_mut().zip(fixed_widths) {
        let width = if fixed == 0.0 {
            (width - used).max(0.0)
        } else {
            fixed
        };
        *slot = Rect::from_min_size(pos2(x, area.top()), Vec2::new(width, area.height()));
        x += width + gap;
    }
    slots
}

/// Desenha o cabeçalho e devolve a ordem depois do clique, se houve.
pub fn header(ui: &mut Ui, tokens: &Tokens, sort: SortOrder, width: f32) -> Option<SortOrder> {
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), CONTROL_HEIGHT),
        Sense::hover(),
    );
    ui.painter().rect_filled(area, 0.0, tokens.surface_2);
    let rows_area = Rect::from_min_size(area.min, Vec2::new(width, CONTROL_HEIGHT));
    let mut clicked = None;
    for (column, slot) in COLUMNS.into_iter().zip(slots(rows_area)) {
        let response = ui.interact(
            slot.expand2(Vec2::new(6.0, 0.0)),
            ui.scope_id().with(column.title()),
            Sense::click(),
        );
        let direction = sort.filter(|(current, _)| *current == column);
        response.widget_info(|| WidgetInfo::labeled(Role::ColumnHeader, true, column.title()));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            if let Some((_, descending)) = direction {
                node.set_sort_direction(if descending {
                    SortDirection::Descending
                } else {
                    SortDirection::Ascending
                });
            }
        });
        let color = if direction.is_some() || response.hovered() {
            tokens.text
        } else {
            tokens.text_2
        };
        let text = ui
            .painter()
            .layout_no_wrap(column.title().to_owned(), theme::caption(), color);
        let (x, arrow_x) = if column.is_number() {
            let x = slot.right() - text.size().x;
            (x, x - 9.0)
        } else {
            (slot.left(), slot.left() + text.size().x + 10.0)
        };
        components::centered_text(ui, x, area, text, color);
        if let Some((_, descending)) = direction {
            let arrow = if descending {
                icons::DESCENDING
            } else {
                icons::ASCENDING
            };
            let center = pos2(arrow_x, area.center().y);
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                arrow,
                theme::icon(10.0),
                tokens.turquoise_text,
            );
        }
        components::focus_ring(ui, tokens, &response);
        if response.clicked() {
            // Terceiro clique volta para a ordem da fila.
            clicked = Some(match direction {
                None => Some((column, false)),
                Some((_, false)) => Some((column, true)),
                Some((_, true)) => None,
            });
        }
        response.on_hover_text(match direction {
            None => "Ordenar crescente",
            Some((_, false)) => "Ordenar decrescente",
            Some((_, true)) => "Voltar à ordem da fila",
        });
    }
    ui.painter()
        .hline(area.x_range(), area.bottom() - 0.5, (1.0, tokens.border));
    clicked
}

/// Posições de `torrents` que passam no filtro, já na ordem pedida.
pub fn arrange(
    torrents: &[Summary],
    filter: &str,
    state: Option<State>,
    sort: SortOrder,
) -> Vec<usize> {
    let filter = filter.trim().to_lowercase();
    let mut view: Vec<usize> = (0..torrents.len())
        .filter(|position| {
            let torrent = &torrents[*position];
            state.is_none_or(|state| torrent.state == state)
                && (filter.is_empty() || torrent.name.to_lowercase().contains(&filter))
        })
        .collect();
    view.sort_by_key(|position| torrents[*position].position);
    let Some((column, descending)) = sort else {
        return view;
    };
    if column == Column::Name {
        let name = |position: &usize| torrents[*position].name.to_lowercase();
        if descending {
            view.sort_by_cached_key(|position| Reverse(name(position)));
        } else {
            view.sort_by_cached_key(name);
        }
        return view;
    }
    view.sort_by(|one, other| {
        let compared = compare(&torrents[*one], &torrents[*other], column);
        if descending {
            compared.reverse()
        } else {
            compared
        }
    });
    view
}

fn compare(one: &Summary, other: &Summary, column: Column) -> Ordering {
    let ratio = |torrent: &Summary| torrent.uploaded as f64 / torrent.size.max(1) as f64;
    match column {
        Column::Name => one.name.cmp(&other.name),
        Column::State => (one.state as u8).cmp(&(other.state as u8)),
        Column::Pieces => one.progress().total_cmp(&other.progress()),
        Column::Down => one.down_rate.cmp(&other.down_rate),
        Column::Up => one.up_rate.cmp(&other.up_rate),
        Column::Eta => one
            .eta
            .unwrap_or(Duration::MAX)
            .cmp(&other.eta.unwrap_or(Duration::MAX)),
        Column::Ratio => ratio(one).total_cmp(&ratio(other)),
        Column::Size => one.size.cmp(&other.size),
    }
}

/// Torrents selecionados, onde o teclado está e de onde o Shift estende.
#[derive(Debug, Default)]
pub struct Selection {
    pub ids: HashSet<Id>,
    pub cursor: Option<Id>,
    anchor: Option<Id>,
}

impl Selection {
    pub fn only(&mut self, id: Id) {
        self.ids = HashSet::from([id]);
        (self.cursor, self.anchor) = (Some(id), Some(id));
    }

    pub fn toggle(&mut self, id: Id) {
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
        (self.cursor, self.anchor) = (Some(id), Some(id));
    }

    /// Da âncora até `id`, na ordem mostrada.
    pub fn extend(&mut self, id: Id, shown: &[Id]) {
        let place_of = |target: Id| shown.iter().position(|shown| *shown == target);
        let Some((start, end)) = self.anchor.and_then(place_of).zip(place_of(id)) else {
            self.only(id);
            return;
        };
        self.ids = shown[start.min(end)..=start.max(end)]
            .iter()
            .copied()
            .collect();
        self.cursor = Some(id);
    }

    pub fn all(&mut self, shown: &[Id]) {
        self.ids = shown.iter().copied().collect();
        self.cursor = self.cursor.or(shown.first().copied());
        self.anchor = self.anchor.or(self.cursor);
    }

    /// Solta quem saiu da vista: remover nunca atinge o que o filtro esconde.
    /// O cursor passa para quem ficou no lugar dele, sem selecionar: a pessoa não pediu.
    pub fn reconcile(&mut self, before: &[Id], shown: &[Id]) {
        let present: HashSet<Id> = shown.iter().copied().collect();
        self.ids.retain(|id| present.contains(id));
        self.anchor = self.anchor.filter(|id| present.contains(id));
        let Some(cursor) = self.cursor.filter(|id| !present.contains(id)) else {
            return;
        };
        let place = before.iter().position(|id| *id == cursor).unwrap_or(0);
        self.cursor = shown.get(place.min(shown.len().saturating_sub(1))).copied();
    }
}

/// Baixando com zero pares não é o mesmo que baixar: a pessoa precisa ver que está preso.
pub fn has_no_peers(torrent: &Summary) -> bool {
    torrent.state == State::Downloading && torrent.peers == 0
}

pub fn shown_state(torrent: &Summary) -> String {
    if has_no_peers(torrent) {
        return "sem pares".to_owned();
    }
    if torrent.awaiting_choice {
        return "aguardando escolha".to_owned();
    }
    torrent.state.to_string()
}

pub fn state_mark(state: State, tokens: &Tokens) -> (char, Color32) {
    match state {
        State::FetchingMetadata => (icons::SEARCHING, tokens.text_2),
        State::Verifying => (icons::VERIFYING, tokens.verifying),
        State::Downloading => (icons::DOWNLOADING, tokens.turquoise_text),
        State::Seeding => (icons::SEEDING, tokens.seeding),
        State::Queued => (icons::QUEUED, tokens.text_2),
        State::Stopped => (icons::STOPPED, tokens.text_2),
        State::Completed => (icons::COMPLETED, tokens.turquoise_text),
        State::Failed => (icons::ALERT, tokens.error),
    }
}

/// O que o leitor de tela diz da linha: só o que faz sentido naquele estado.
fn row_label(torrent: &Summary) -> String {
    let mut parts = vec![torrent.name.clone(), torrent.state.to_string()];
    if has_no_peers(torrent) || torrent.awaiting_choice {
        parts.push(shown_state(torrent));
    }
    if torrent.state != State::FetchingMetadata {
        parts.push(format::percent(torrent.downloaded, torrent.size));
    }
    match torrent.state {
        State::Downloading => {
            parts.push(format::rate(torrent.down_rate));
            if torrent.eta.is_some() {
                parts.push(format!("restam {}", format::time_left(torrent.eta)));
            }
        }
        State::Seeding => {
            parts.push(format!("enviando {}", format::rate(torrent.up_rate)));
        }
        _ => {}
    }
    parts.extend(torrent.error.clone());
    parts.join(", ")
}

pub struct Row<'a> {
    pub torrent: &'a Summary,
    pub position: usize,
    pub selected: bool,
    /// Uma linha só recebe Tab; as setas andam nas outras.
    pub focusable: bool,
}

pub fn row_id(id: Id) -> egui::Id {
    egui::Id::unique(("row", id))
}

pub fn row(
    ui: &mut Ui,
    tokens: &Tokens,
    bars: &mut PieceBars,
    data: &Row,
    reduce_motion: bool,
) -> Response {
    let torrent = data.torrent;
    let (_, area) = ui.allocate_space(Vec2::new(ui.available_width(), CONTROL_HEIGHT));
    let sense = if data.focusable {
        Sense::click()
    } else {
        Sense::CLICK
    };
    let response = ui.interact(area, row_id(torrent.id), sense);
    response.widget_info(|| WidgetInfo::labeled(Role::Row, true, row_label(torrent)));
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_selected(data.selected);
        node.set_row_index(data.position);
        node.set_description(format!(
            "{}, ratio {}",
            format::bytes(torrent.size),
            format::ratio(torrent.uploaded, torrent.size)
        ));
    });

    if data.selected {
        ui.painter().rect_filled(area, 0.0, tokens.surface_2);
        let mark = Rect::from_min_size(area.min, Vec2::new(3.0, CONTROL_HEIGHT));
        ui.painter().rect_filled(mark, 0.0, tokens.turquoise);
    } else if response.hovered() {
        let background = tokens.surface.lerp_to_gamma(tokens.surface_2, 0.6);
        ui.painter().rect_filled(area, 0.0, background);
    }
    let [name, state, pieces, down_rate, up_rate, eta, ratio, size] = slots(area);

    let text =
        components::truncated_text(ui, &torrent.name, theme::body(), tokens.text, name.width());
    let truncated = text.job.text != torrent.name;
    components::centered_text(ui, name.left(), name, text, tokens.text);

    let (icon, color) = if has_no_peers(torrent) {
        (icons::NO_PEERS, tokens.verifying)
    } else {
        state_mark(torrent.state, tokens)
    };
    components::draw_icon(ui, pos2(state.left() + 8.0, state.center().y), icon, color);
    let text_color = match torrent.state {
        State::Failed => tokens.error,
        _ if has_no_peers(torrent) => tokens.verifying,
        State::Downloading | State::Seeding | State::Verifying => tokens.text,
        _ => tokens.text_2,
    };
    let shown = match shown_state(torrent) {
        long if !is_narrow(area) => long,
        _ if torrent.awaiting_choice => "aguardando".to_owned(),
        _ if torrent.state == State::FetchingMetadata => "metadados".to_owned(),
        short => short,
    };
    let text = ui
        .painter()
        .layout_no_wrap(shown, theme::body(), text_color);
    components::centered_text(ui, state.left() + 22.0, state, text, text_color);

    let bar = Rect::from_min_max(
        pos2(pieces.left(), pieces.center().y - 7.0),
        pos2(pieces.right() - NUMBER_WIDTH, pieces.center().y + 7.0),
    );
    let water = cells(torrent);
    bars.draw(ui.painter(), bar, torrent, &water, tokens, reduce_motion);

    let known = torrent.state != State::FetchingMetadata;
    let number = |slot: Rect, text: Option<String>| {
        let color = if text.is_some() {
            tokens.text
        } else {
            tokens.text_2
        };
        ui.painter().text(
            pos2(slot.right(), slot.center().y),
            egui::Align2::RIGHT_CENTER,
            text.unwrap_or_else(|| "–".to_owned()),
            theme::number(),
            color,
        );
    };
    let rate = |value: u64| (value > 0).then(|| format::rate(value));
    number(
        pieces,
        known.then(|| format::percent(torrent.downloaded, torrent.size)),
    );
    number(down_rate, rate(torrent.down_rate));
    number(up_rate, rate(torrent.up_rate));
    number(
        eta,
        (torrent.state == State::Downloading).then(|| format::time_left(torrent.eta)),
    );
    number(
        ratio,
        known.then(|| format::ratio(torrent.uploaded, torrent.size)),
    );
    number(size, known.then(|| format::bytes(torrent.size)));

    components::focus_ring(ui, tokens, &response);
    match (&torrent.error, truncated) {
        (Some(error), _) => response.on_hover_text(format!("{}\n{error}", torrent.name)),
        (None, true) => response.on_hover_text(&torrent.name),
        (None, false) => response,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn torrent(number: u8, name: &str, state: State, size: u64) -> Summary {
        Summary {
            id: Id([number; 20]),
            name: name.into(),
            dir: PathBuf::new(),
            state,
            error: None,
            awaiting_choice: false,
            size,
            downloaded: 0,
            uploaded: 0,
            down_rate: 0,
            up_rate: 0,
            eta: None,
            peers: 0,
            position: u32::from(10 - number),
            piece_bar: vec![],
            added_at: 0,
            completed_at: None,
        }
    }

    fn examples() -> Vec<Summary> {
        vec![
            torrent(1, "Serra", State::Downloading, 300),
            torrent(2, "disco", State::Stopped, 100),
            torrent(3, "Água", State::Stopped, 200),
        ]
    }

    #[test]
    fn arrange_filters_and_sorts_and_follows_the_queue_by_default() {
        let torrents = examples();
        assert_eq!(arrange(&torrents, "", None, None), [2, 1, 0]);
        assert_eq!(arrange(&torrents, " SER ", None, None), [0]);
        assert_eq!(arrange(&torrents, "", Some(State::Stopped), None), [2, 1]);
        let by_name = Some((Column::Name, false));
        assert_eq!(arrange(&torrents, "", None, by_name), [1, 0, 2]);
        let largest_first = Some((Column::Size, true));
        assert_eq!(arrange(&torrents, "", None, largest_first), [0, 2, 1]);
    }

    #[test]
    fn selection_extends_from_the_anchor_and_drops_what_the_filter_hid() {
        let ids: Vec<Id> = (0..5).map(|number| Id([number; 20])).collect();
        let mut selection = Selection::default();
        selection.only(ids[2]);
        selection.extend(ids[4], &ids);
        assert_eq!(selection.ids.len(), 3);
        selection.extend(ids[1], &ids);
        assert_eq!(selection.ids, HashSet::from([ids[1], ids[2]]));

        selection.reconcile(&ids, &[ids[0], ids[2], ids[3]]);
        assert_eq!(selection.ids, HashSet::from([ids[2]]));
        assert_eq!(selection.cursor, Some(ids[2]));

        selection.reconcile(&ids, &[]);
        assert!(selection.ids.is_empty() && selection.cursor.is_none());
    }

    #[test]
    fn removed_row_hands_the_cursor_to_its_neighbor_without_selecting() {
        let ids: Vec<Id> = (0..3).map(|number| Id([number; 20])).collect();
        let mut selection = Selection::default();
        selection.only(ids[1]);
        selection.reconcile(&ids, &[ids[0], ids[2]]);
        assert_eq!(selection.cursor, Some(ids[2]));
        assert!(selection.ids.is_empty());
    }

    #[test]
    fn zero_peers_only_shows_on_downloading_torrents() {
        let shown: Vec<String> = examples().iter().map(shown_state).collect();
        assert_eq!(shown, ["sem pares", "parado", "parado"]);
    }
}
