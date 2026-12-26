//! Os arquivos de um torrent em árvore, com caixa de marcar em cada arquivo e em cada pasta.

use std::path::Path;

use egui::{Checkbox, Rect, ScrollArea, TextWrapMode, Ui, UiBuilder, Vec2, pos2};

use crate::{
    components,
    theme::{self, Tokens},
};

pub const ROW_HEIGHT: f32 = 24.0;
const INDENT: f32 = 18.0;

/// Montada uma vez por torrent: ordenar milhares de caminhos a cada quadro pesaria.
#[derive(Debug, Default)]
pub struct FileTree {
    /// Posição de cada arquivo na lista original, na ordem dos caminhos.
    order: Vec<usize>,
    rows: Vec<Row>,
}

#[derive(Debug, PartialEq, Eq)]
struct Row {
    name: String,
    depth: usize,
    /// Trecho de `order` que a linha cobre: um arquivo, ou tudo o que há na pasta.
    start: usize,
    end: usize,
    dir: bool,
}

impl FileTree {
    pub fn build(paths: &[&Path]) -> Self {
        let mut order: Vec<usize> = (0..paths.len()).collect();
        // Pela ordem de componentes, o que está numa pasta fica junto.
        order.sort_by_key(|position| paths[*position]);
        let mut rows: Vec<Row> = Vec::new();
        // Pastas abertas: o nome e a linha de cada uma.
        let mut open_dirs: Vec<(String, usize)> = Vec::new();
        for (place, position) in order.iter().enumerate() {
            let mut parts: Vec<String> = paths[*position]
                .iter()
                .map(|part| part.to_string_lossy().into_owned())
                .collect();
            let name = parts.pop().unwrap_or_default();
            let common = open_dirs
                .iter()
                .zip(&parts)
                .take_while(|((open, _), part)| open == *part)
                .count();
            for (_, row) in open_dirs.drain(common..) {
                rows[row].end = place;
            }
            for part in parts.into_iter().skip(common) {
                open_dirs.push((part.clone(), rows.len()));
                rows.push(Row {
                    name: part,
                    depth: open_dirs.len() - 1,
                    start: place,
                    end: place,
                    dir: true,
                });
            }
            rows.push(Row {
                name,
                depth: open_dirs.len(),
                start: place,
                end: place + 1,
                dir: false,
            });
        }
        for (_, row) in open_dirs {
            rows[row].end = order.len();
        }
        Self { order, rows }
    }

    /// `is_checked` e `note` recebem posições na lista original. Devolve os arquivos que a pessoa
    /// marcou ou desmarcou agora, com o valor novo.
    pub fn show(
        &self,
        ui: &mut Ui,
        tokens: &Tokens,
        height: f32,
        is_checked: impl Fn(usize) -> bool,
        note: impl Fn(&[usize]) -> String,
    ) -> Option<(Vec<usize>, bool)> {
        let mut changed = None;
        let base = ui.unique_id().with("tree");
        let total = self.rows.len();
        ScrollArea::vertical()
            .id_salt(base)
            .max_height(height)
            .auto_shrink([false, true])
            .show_viewport(ui, |ui, viewport| {
                ui.set_height(total as f32 * ROW_HEIGHT);
                let top = ui.max_rect().top();
                // Uma linha a mais de cada lado, para o Tab ter para onde ir e a rolagem acompanhar.
                let first = ((viewport.min.y / ROW_HEIGHT) as usize).saturating_sub(1);
                let last = ((viewport.max.y / ROW_HEIGHT).ceil() as usize + 1).min(total);
                for index in first..last {
                    let row = &self.rows[index];
                    let area = Rect::from_min_size(
                        pos2(ui.max_rect().left(), top + index as f32 * ROW_HEIGHT),
                        Vec2::new(ui.max_rect().width(), ROW_HEIGHT),
                    );
                    let inside = &self.order[row.start..row.end];
                    let checked_count = inside
                        .iter()
                        .filter(|position| is_checked(**position))
                        .count();
                    let mut checked = checked_count == inside.len();
                    let note =
                        ui.painter()
                            .layout_no_wrap(note(inside), theme::number(), tokens.text_2);
                    let mut check_area = area.shrink2(Vec2::new(4.0, 0.0));
                    check_area.min.x += row.depth as f32 * INDENT;
                    check_area.max.x -= note.size().x + 12.0;
                    let place = UiBuilder::new()
                        .max_rect(check_area)
                        .scope_id(base.with(index));
                    ui.scope_builder(place, |ui| {
                        ui.style_mut().wrap_mode = Some(TextWrapMode::Truncate);
                        ui.spacing_mut().interact_size.y = ROW_HEIGHT;
                        let name = if row.dir {
                            format!("{}/", row.name)
                        } else {
                            row.name.clone()
                        };
                        let response = ui.add(
                            Checkbox::new(&mut checked, name)
                                .indeterminate(checked_count > 0 && checked_count < inside.len()),
                        );
                        components::focus_ring(ui, tokens, &response);
                        if response.changed() {
                            changed = Some((inside.to_vec(), checked));
                        }
                        response.on_hover_text(&row.name);
                    });
                    let x = area.right() - 4.0 - note.size().x;
                    components::centered_text(ui, x, area, note, tokens.text_2);
                }
            });
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirs_group_the_files_inside_in_any_order_of_arrival() {
        let paths = [
            Path::new("som/b.flac"),
            Path::new("capa.jpg"),
            Path::new("som/extra/c.flac"),
            Path::new("som/a.flac"),
        ];
        let tree = FileTree::build(&paths);
        let rows: Vec<_> = tree
            .rows
            .iter()
            .map(|row| {
                let mut inside = tree.order[row.start..row.end].to_vec();
                inside.sort_unstable();
                (row.name.as_str(), row.depth, row.dir, inside)
            })
            .collect();
        assert_eq!(
            rows,
            [
                ("capa.jpg", 0, false, vec![1]),
                ("som", 0, true, vec![0, 2, 3]),
                ("a.flac", 1, false, vec![3]),
                ("b.flac", 1, false, vec![0]),
                ("extra", 1, true, vec![2]),
                ("c.flac", 2, false, vec![2]),
            ]
        );
    }
}
