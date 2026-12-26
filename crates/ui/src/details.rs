//! O painel do torrent selecionado: o canal grande, o que está acontecendo, os arquivos e os dados.

use std::path::Path;

use egui::{
    Align, Layout, RichText, ScrollArea, Sense, Ui, UiBuilder, Vec2, WidgetInfo, accesskit::Role,
    pos2,
};
use seedpace_core::{Details, FileDetails, Id, Snapshot, Source, State, Summary, format};

use crate::{
    FrameData, Request, Screen,
    components::{self, Emphasis, button},
    icons,
    list::{has_no_peers, shown_state, state_mark},
    paths::shorten,
    piece_bar::{PieceBars, cells},
    theme::{self, CONTROL_HEIGHT, Tokens},
    tree::FileTree,
};

/// O que o painel guarda entre quadros.
#[derive(Debug, Default)]
pub(crate) struct DetailsPanel {
    tree: Option<(Id, usize, FileTree)>,
    bar: PieceBars,
    /// Torrent cujo magnet acabou de ser copiado.
    copied: Option<Id>,
}

impl Screen {
    pub(crate) fn details_panel(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        data: &FrameData,
        requests: &mut Vec<Request>,
    ) {
        let top = ui.max_rect();
        ui.painter()
            .hline(top.x_range(), top.top() - 8.0, (1.0, tokens.border));
        self.details.bar.begin_frame();
        let selected = self.selection.ids.len();
        let torrent = self
            .selected_torrents(data.snapshot)
            .next()
            .filter(|_| selected == 1)
            .cloned();
        let Some(torrent) = torrent else {
            let explanation = match selected {
                0 => "Selecione um torrent para ver os pedaços e os arquivos.".to_owned(),
                count => format!(
                    "{count} torrents selecionados. Espaço pausa ou retoma e Delete remove."
                ),
            };
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new(explanation).color(tokens.text_2));
            });
            return;
        };
        let details = data
            .details
            .filter(|(id, _)| *id == torrent.id)
            .map(|(_, details)| details);
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
        self.title_row(ui, tokens, &torrent, requests);
        ui.add_space(4.0);
        status_line(ui, tokens, &torrent, data.snapshot);
        ui.add_space(8.0);
        self.large_bar(ui, tokens, &torrent, details);
        ui.add_space(8.0);

        let area = ui.available_rect_before_wrap();
        let facts_width = (area.width() * 0.46).clamp(340.0, 520.0);
        let mut files = area;
        files.max.x -= facts_width + 16.0;
        let mut facts = area;
        facts.min.x = files.max.x + 16.0;
        ui.scope_builder(UiBuilder::new().max_rect(files), |ui| {
            self.files(ui, tokens, &torrent, details, requests);
        });
        ui.scope_builder(UiBuilder::new().max_rect(facts), |ui| {
            self.facts(ui, tokens, &torrent, details);
        });
    }

    /// Nome e o que dá para fazer neste estado.
    fn title_row(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        requests: &mut Vec<Request>,
    ) {
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), CONTROL_HEIGHT),
            Layout::right_to_left(Align::Center),
            |ui| {
                components::in_order(ui, |ui| {
                    self.torrent_actions(ui, tokens, torrent, requests);
                });
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    let width = ui.available_width();
                    let name = components::truncated_text(
                        ui,
                        &torrent.name,
                        theme::heading(),
                        tokens.text,
                        width,
                    );
                    ui.label(name).on_hover_text(&torrent.name);
                });
            },
        );
    }

    fn torrent_actions(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        requests: &mut Vec<Request>,
    ) {
        let id = torrent.id;
        if torrent.state == State::FetchingMetadata {
            let cancel = button(
                ui,
                tokens,
                Emphasis::Regular,
                icons::CLEAR,
                "Cancelar busca",
                false,
            );
            if cancel.clicked() {
                // Nada foi escrito no disco: não há o que confirmar.
                requests.push(Request::Remove(id, false));
            }
            return;
        }
        if torrent.awaiting_choice {
            let choose = button(
                ui,
                tokens,
                Emphasis::Primary,
                icons::ADD,
                "Escolher pasta e arquivos",
                false,
            );
            if choose.clicked() {
                self.open([Source::Pending(id)]);
                ui.ctx().request_repaint();
            }
            return;
        }
        if matches!(torrent.state, State::Queued | State::Downloading) {
            let position = torrent.position;
            for (icon, text, to) in [
                (icons::MOVE_TO_TOP, "Para o topo da fila", 0),
                (icons::MOVE_UP, "Subir na fila", position.saturating_sub(1)),
                (
                    icons::MOVE_DOWN,
                    "Descer na fila",
                    position.saturating_add(1),
                ),
            ] {
                if button(ui, tokens, Emphasis::Subtle, icon, text, true).clicked() {
                    requests.push(Request::MoveInQueue(id, to));
                }
            }
        }
        if !matches!(torrent.state, State::Verifying | State::Failed) {
            let verify = button(
                ui,
                tokens,
                Emphasis::Regular,
                icons::VERIFYING,
                "Verificar de novo",
                false,
            );
            if verify.clicked() {
                requests.push(Request::Verify(id));
            }
        }
        if !torrent.dir.as_os_str().is_empty() {
            let open = button(
                ui,
                tokens,
                Emphasis::Regular,
                icons::OPEN_FOLDER,
                "Abrir pasta",
                false,
            );
            if open.clicked() {
                requests.push(Request::OpenFolder(torrent.dir.clone()));
            }
        }
        if torrent.state == State::Failed {
            let retry = button(
                ui,
                tokens,
                Emphasis::Primary,
                icons::VERIFYING,
                "Tentar de novo",
                false,
            );
            if retry.clicked() {
                requests.push(Request::Resume(id));
            }
        }
    }

    fn large_bar(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        details: Option<&Details>,
    ) {
        let (area, response) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::hover());
        let map = details.filter(|details| !details.pieces.is_empty());
        let (water, text) = match map {
            Some(details) => {
                let arrived = pieces_on_disk(details);
                let total = details.piece_count;
                (
                    std::borrow::Cow::Borrowed(details.pieces.as_slice()),
                    format!("{arrived} de {total} pedaços"),
                )
            }
            // Conferindo, com erro ou sem metadados: o motor não tem o mapa.
            None => (
                cells(torrent),
                if torrent.state == State::FetchingMetadata {
                    "sem a lista de pedaços".to_owned()
                } else {
                    format!(
                        "{} no disco",
                        format::percent(torrent.downloaded, torrent.size)
                    )
                },
            ),
        };
        let label = ui
            .painter()
            .layout_no_wrap(text.clone(), theme::number(), tokens.text);
        let mut bar = area;
        bar.max.x -= label.size().x + 12.0;
        let reduce_motion = self.applied.is_some_and(|(_, reduce_motion)| reduce_motion);
        self.details
            .bar
            .draw(ui.painter(), bar, torrent, &water, tokens, reduce_motion);
        components::centered_text(ui, area.right() - label.size().x, area, label, tokens.text);
        response.widget_info(|| WidgetInfo::labeled(Role::ProgressIndicator, true, &text));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_min_numeric_value(0.0);
            node.set_max_numeric_value(100.0);
            node.set_numeric_value(f64::from(torrent.progress()) * 100.0);
        });
    }

    fn files(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        details: Option<&Details>,
        requests: &mut Vec<Request>,
    ) {
        let files = details.map_or(&[][..], |details| &details.files);
        if files.is_empty() {
            let explanation = match (torrent.state, details) {
                (State::FetchingMetadata, _) => {
                    "A lista de arquivos aparece quando os pares responderem."
                }
                (_, None) => "Lendo os arquivos…",
                _ => "Sem a lista de arquivos deste torrent.",
            };
            ui.label(RichText::new(explanation).color(tokens.text_2));
            return;
        }
        let cached = self
            .details
            .tree
            .as_ref()
            .is_some_and(|(id, count, _)| (*id, *count) == (torrent.id, files.len()));
        if !cached {
            let paths: Vec<&Path> = files.iter().map(|file| file.path.as_path()).collect();
            self.details.tree = Some((torrent.id, files.len(), FileTree::build(&paths)));
        }
        let Some((_, _, tree)) = &self.details.tree else {
            return;
        };
        // O motor recusa a troca conferindo, e sem pasta escolhida não há o que trocar.
        let can_change = torrent.state != State::Verifying && !torrent.awaiting_choice;
        let height = ui.available_height();
        let changed = ui
            .add_enabled_ui(can_change, |ui| {
                tree.show(
                    ui,
                    tokens,
                    height,
                    |position| files[position].selected,
                    |inside| file_note(files, inside),
                )
            })
            .inner;
        if let Some((positions, value)) = changed {
            let choice = files
                .iter()
                .enumerate()
                .filter(|(position, file)| {
                    if positions.contains(position) {
                        value
                    } else {
                        file.selected
                    }
                })
                .map(|(_, file)| file.index)
                .collect();
            requests.push(Request::SelectFiles(torrent.id, choice));
        }
    }

    /// Duas colunas e a pasta por baixo: cabe sem rolar no menor tamanho.
    fn facts(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        torrent: &Summary,
        details: Option<&Details>,
    ) {
        let known = torrent.state != State::FetchingMetadata;
        let blank = || "–".to_owned();
        let if_known = |value: String| if known { value } else { blank() };
        let totals = [
            ("Tamanho", if_known(format::bytes(torrent.size))),
            ("Baixado", if_known(format::bytes(torrent.downloaded))),
            ("Enviado", format::bytes(torrent.uploaded)),
            (
                "Ratio",
                if_known(format::ratio(torrent.uploaded, torrent.size)),
            ),
        ];
        let pieces = details
            .filter(|details| details.piece_count > 0)
            .map(|details| {
                format!(
                    "{} × {}",
                    details.piece_count,
                    format::bytes(details.piece_size.into())
                )
            });
        let origin = [
            ("Pares", torrent.peers.to_string()),
            (
                "Trackers",
                details.map_or_else(blank, |details| details.trackers.to_string()),
            ),
            ("Pedaços", pieces.unwrap_or_else(blank)),
            ("Info hash", torrent.id.to_string()),
        ];
        ScrollArea::vertical()
            .id_salt("facts")
            .auto_shrink(false)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 2.0);
                ui.spacing_mut().interact_size.y = 18.0;
                let full_width = ui.available_width() - 8.0;
                // A segunda coluna tem os valores mais compridos.
                ui.horizontal_top(|ui| {
                    for (column, width) in
                        [(totals, full_width * 0.44), (origin, full_width * 0.56)]
                    {
                        ui.allocate_ui_with_layout(
                            Vec2::new(width, 80.0),
                            Layout::top_down(Align::Min),
                            |ui| {
                                ui.set_width(width);
                                for (name, value) in column {
                                    fact(ui, tokens, name, &value);
                                }
                            },
                        );
                    }
                });
                if !torrent.dir.as_os_str().is_empty() {
                    fact(
                        ui,
                        tokens,
                        "Pasta",
                        &shorten(self.home.as_deref(), &torrent.dir),
                    );
                }
                let Some(details) = details else { return };
                ui.add_space(6.0);
                let copied = self.details.copied == Some(torrent.id);
                let (icon, text) = if copied {
                    (icons::COMPLETED, "Magnet copiado")
                } else {
                    (icons::COPY, "Copiar magnet")
                };
                if button(ui, tokens, Emphasis::Regular, icon, text, false).clicked() {
                    ui.ctx().copy_text(details.magnet.clone());
                    self.details.copied = Some(torrent.id);
                }
            });
    }
}

fn fact(ui: &mut Ui, tokens: &Tokens, name: &str, value: &str) {
    ui.horizontal(|ui| {
        let (area, _) = ui.allocate_exact_size(Vec2::new(64.0, 18.0), Sense::hover());
        ui.painter().text(
            pos2(area.left(), area.center().y),
            egui::Align2::LEFT_CENTER,
            name,
            theme::caption(),
            tokens.text_2,
        );
        let width = ui.available_width() - 4.0;
        let galley = components::truncated_text(ui, value, theme::number(), tokens.text, width);
        let truncated = galley.job.text != value;
        let response = ui.label(galley);
        // O leitor de tela ouve o nome do dado junto com o valor.
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, format!("{name}: {value}")));
        if truncated {
            response.on_hover_text(value);
        }
    });
}

fn file_note(files: &[FileDetails], inside: &[usize]) -> String {
    let sum_of = |value: fn(&FileDetails) -> u64| -> u64 {
        inside.iter().map(|position| value(&files[*position])).sum()
    };
    let size = sum_of(|file| file.size);
    format!(
        "{}  {}",
        format::percent(sum_of(|file| file.downloaded), size),
        format::bytes(size)
    )
}

/// Com um valor por pedaço, a conta é exata; com o mapa reduzido, é a média das células.
fn pieces_on_disk(details: &Details) -> u32 {
    let cells = details.pieces.len();
    if cells == details.piece_count as usize {
        let full = details.pieces.iter().filter(|level| **level == 255);
        return full.count() as u32;
    }
    let water: u64 = details.pieces.iter().map(|level| u64::from(*level)).sum();
    (water * u64::from(details.piece_count) / (cells.max(1) as u64 * 255)) as u32
}

/// Uma frase sobre o que está acontecendo e o que a pessoa pode fazer.
fn status_line(ui: &mut Ui, tokens: &Tokens, torrent: &Summary, snapshot: &Snapshot) {
    let (icon, color) = if has_no_peers(torrent) {
        (icons::NO_PEERS, tokens.verifying)
    } else {
        state_mark(torrent.state, tokens)
    };
    let explanation = explain(torrent, snapshot);
    let shown = shown_state(torrent);
    let mut letters = shown.chars();
    let state: String = letters
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(letters)
        .collect();
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 18.0),
        Layout::left_to_right(Align::Center),
        |ui| {
            let (area, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
            components::draw_icon(ui, area.center(), icon, color);
            let state_color = if torrent.state == State::Failed {
                tokens.error
            } else {
                tokens.text
            };
            ui.label(
                RichText::new(state)
                    .font(theme::emphasis())
                    .color(state_color),
            );
            let width = ui.available_width();
            let color = if torrent.state == State::Failed {
                tokens.error
            } else {
                tokens.text_2
            };
            let galley =
                components::truncated_text(ui, &explanation, theme::body(), color, width - 4.0);
            ui.label(galley).on_hover_text(&explanation);
        },
    );
}

fn peers(count: u32) -> String {
    match count {
        1 => "1 par".to_owned(),
        count => format!("{count} pares"),
    }
}

fn explain(torrent: &Summary, snapshot: &Snapshot) -> String {
    let position = torrent.position + 1;
    let ratio = format::ratio(torrent.uploaded, torrent.size);
    if has_no_peers(torrent) {
        return "Segura uma vaga da fila sem receber nada: desça na fila ou pause para liberar."
            .to_owned();
    }
    if torrent.state == State::Failed {
        return torrent.error.clone().unwrap_or_default();
    }
    if torrent.awaiting_choice {
        return "A lista de arquivos chegou. Falta escolher onde salvar e o que baixar.".to_owned();
    }
    match torrent.state {
        State::FetchingMetadata => {
            "Pedindo a lista de arquivos aos pares. Fechar o app não cancela a busca.".to_owned()
        }
        State::Verifying => "Conferindo cada pedaço que já está no disco.".to_owned(),
        State::Downloading => format!(
            "{} de {}, restam {}.",
            format::rate(torrent.down_rate),
            peers(torrent.peers),
            format::time_left(torrent.eta)
        ),
        State::Seeding => {
            let ratio_target = snapshot
                .config
                .ratio_target
                .map_or_else(String::new, |ratio_target| {
                    format!(" de {}", format!("{ratio_target:.2}").replace('.', ","))
                });
            format!(
                "Enviando {} para {}. Ratio {ratio}{ratio_target}.",
                format::rate(torrent.up_rate),
                peers(torrent.peers)
            )
        }
        State::Queued => format!(
            "Posição {position}. Começa quando houver vaga: até {} baixam ao mesmo tempo.",
            snapshot.config.max_downloading
        ),
        State::Stopped => "Retomar continua de onde parou.".to_owned(),
        State::Completed => format!("Não está enviando. Retomar volta a semear. Ratio {ratio}."),
        State::Failed => String::new(),
    }
}
