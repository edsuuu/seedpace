//! O canal de pedaços: 48 células que enchem de água conforme o torrent chega.

use std::{borrow::Cow, collections::HashMap};

use egui::{Color32, Painter, Rect, Stroke, StrokeKind, pos2};
use seedpace_core::{Id, State, Summary};

use crate::theme::Tokens;

pub const CELLS: usize = 48;
const ARRIVAL_SECONDS: f64 = 0.25;
const SWEEP_SECONDS: f64 = 0.7;

/// Água por célula. Sem o mapa do motor, enche da esquerda para a direita pelo progresso.
pub fn cells(torrent: &Summary) -> Cow<'_, [u8]> {
    if !torrent.piece_bar.is_empty() {
        return Cow::Borrowed(&torrent.piece_bar);
    }
    let filled = torrent.progress() * CELLS as f32;
    let level = |index| ((filled - index as f32).clamp(0.0, 1.0) * 255.0) as u8;
    Cow::Owned((0..CELLS).map(level).collect())
}

pub fn water_color(state: State, tokens: &Tokens) -> Color32 {
    match state {
        State::Downloading | State::Completed => tokens.turquoise,
        State::Seeding => tokens.seeding,
        State::Verifying => tokens.verifying,
        State::Failed => tokens.error,
        State::Stopped | State::Queued | State::FetchingMetadata => tokens.text_2,
    }
}

/// O que cada canal à vista mostrava no quadro anterior, para animar só o que mudou.
#[derive(Debug, Default)]
pub struct PieceBars {
    before: HashMap<Id, Water>,
    now: HashMap<Id, Water>,
}

#[derive(Debug)]
struct Water {
    previous: Vec<u8>,
    current: Vec<u8>,
    arrived_at: f64,
    complete: bool,
    finished_at: f64,
}

impl PieceBars {
    /// Esquece os canais que saíram da vista: rolar 10.000 linhas não acumula memória.
    pub fn begin_frame(&mut self) {
        self.before = std::mem::take(&mut self.now);
    }

    /// `cells` são as do canal da linha ([`cells`]) ou as do mapa grande do detalhe.
    pub fn draw(
        &mut self,
        painter: &Painter,
        area: Rect,
        torrent: &Summary,
        cells: &[u8],
        tokens: &Tokens,
        reduce_motion: bool,
    ) {
        let now = painter.ctx().input(|data| data.time);
        let complete = matches!(torrent.state, State::Seeding | State::Completed);
        let mut water = self.before.remove(&torrent.id).unwrap_or_else(|| Water {
            previous: cells.to_vec(),
            current: cells.to_vec(),
            arrived_at: f64::NEG_INFINITY,
            complete,
            finished_at: f64::NEG_INFINITY,
        });
        if water.current != cells {
            water.previous = std::mem::replace(&mut water.current, cells.to_vec());
            water.arrived_at = now;
        }
        if complete && !water.complete {
            water.finished_at = now;
        }
        water.complete = complete;

        let fraction = |since: f64, duration: f64| {
            if reduce_motion {
                return 1.0;
            }
            ((now - since) / duration).clamp(0.0, 1.0) as f32
        };
        let arrival = fraction(water.arrived_at, ARRIVAL_SECONDS);
        let sweep = fraction(water.finished_at, SWEEP_SECONDS);
        if arrival < 1.0 || sweep < 1.0 {
            painter.ctx().request_repaint();
        }
        let color = water_color(torrent.state, tokens);
        paint(painter, area, &water, (arrival, sweep), color, tokens);
        self.now.insert(torrent.id, water);
    }
}

/// Canal sem torrent: as células aparecem uma a uma, à espera.
pub fn draw_dry(painter: &Painter, area: Rect, tokens: &Tokens) {
    let stroke = Stroke::new(1.0, tokens.control_border);
    painter.rect(area, 2, tokens.track, stroke, StrokeKind::Inside);
    let bed = area.shrink(1.0);
    for index in 1..CELLS {
        let x = bed.left() + bed.width() * index as f32 / CELLS as f32;
        painter.vline(x, bed.y_range(), (1.0, tokens.surface));
    }
}

fn paint(
    painter: &Painter,
    area: Rect,
    water: &Water,
    (arrival, sweep): (f32, f32),
    color: Color32,
    tokens: &Tokens,
) {
    painter.rect(
        area,
        2,
        tokens.track,
        Stroke::new(1.0, tokens.control_border),
        StrokeKind::Inside,
    );
    let bed = area.shrink(1.0);
    let total = water.current.len();
    let cell = |index: usize| {
        let current = f32::from(water.current[index]);
        let previous = water
            .previous
            .get(index)
            .copied()
            .map_or(current, f32::from);
        let level = previous + (current - previous) * arrival;
        // Acende quem acabou de receber água e, ao concluir, quem está na crista da passada.
        let fresh = if current > previous {
            1.0 - arrival
        } else {
            0.0
        };
        let crest = sweep * (total as f32 + 12.0) - index as f32;
        let on_crest = sweep < 1.0 && (0.0..12.0).contains(&crest);
        let glow = if on_crest { 1.0 } else { fresh };
        (level, glow)
    };
    // Células vizinhas iguais viram um retângulo só: menos vértices e nenhuma emenda.
    let mut start = 0;
    while start < total {
        let (level, glow) = cell(start);
        let mut end = start + 1;
        while end < total && cell(end) == (level, glow) {
            end += 1;
        }
        if level > 0.0 {
            let x = |index: usize| bed.left() + bed.width() * index as f32 / total as f32;
            // Um pedaço perdido no meio ainda precisa aparecer.
            let height = (bed.height() * level / 255.0).max(2.0);
            let column = Rect::from_min_max(
                pos2(x(start), bed.bottom() - height),
                pos2(x(end), bed.bottom()),
            );
            painter.rect_filled(column, 0.0, color.lerp_to_gamma(tokens.text, glow * 0.6));
        }
        start = end;
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn torrent(downloaded: u64, piece_bar: Vec<u8>) -> Summary {
        Summary {
            id: Id([1; 20]),
            name: "fotos-da-serra".into(),
            dir: PathBuf::new(),
            state: State::Downloading,
            error: None,
            awaiting_choice: false,
            size: 96,
            downloaded,
            uploaded: 0,
            down_rate: 0,
            up_rate: 0,
            eta: None,
            peers: 0,
            position: 0,
            piece_bar,
            added_at: 0,
            completed_at: None,
        }
    }

    #[test]
    fn fills_from_the_left_without_a_map_and_uses_the_engines_when_there_is_one() {
        let half = torrent(49, vec![]);
        let half_cells = cells(&half);
        assert_eq!(half_cells.len(), CELLS);
        assert!(half_cells[..24].iter().all(|level| *level == 255));
        assert_eq!(half_cells[24], 127);
        assert!(half_cells[25..].iter().all(|level| *level == 0));
        assert_eq!(*cells(&torrent(49, vec![0, 255, 7])), [0, 255, 7]);
    }
}
