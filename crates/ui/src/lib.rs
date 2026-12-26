//! Interface do Seedpace: função do [`Snapshot`] que devolve [`Request`]s.

pub mod components;
mod details;
mod dialogs;
pub mod icons;
mod list;
mod paths;
pub mod piece_bar;
pub mod theme;
mod tree;

use std::{collections::VecDeque, path::PathBuf};

use egui::{
    Align, Event, FocusDirection, Frame, Key, LayerId, Layout, Modifiers, Order, Panel, RichText,
    ScrollArea, Sense, Ui, UiBuilder, Vec2, ViewportCommand, WidgetInfo, accesskit::Role,
    containers::scroll_area,
};
use seedpace_core::{
    AddOptions, Config, Details, Error, Id, Preview, Snapshot, Source, State, Summary, Theme,
    format,
};

use components::{Emphasis, button, filter_input, in_order, notice, tab};
use details::DetailsPanel;
use dialogs::{Dialog, SettingsDialog};
use list::{Row, Selection, SortOrder};
use piece_bar::PieceBars;
use theme::{CONTROL_HEIGHT, Tokens};

/// Tudo que a tela mostra num quadro.
pub struct FrameData<'a> {
    pub snapshot: &'a Snapshot,
    /// Do torrent pedido por `Request::ShowDetails`.
    pub details: Option<&'a (Id, Details)>,
    /// Resposta do último `Request::Preview`. `None` enquanto não chega.
    pub preview: Option<&'a Result<Preview, Error>>,
    /// Resposta do último `Request::Add` ou `Request::Configure`. `None` enquanto não chega.
    pub reply: Option<&'a Result<(), Error>>,
    /// Resposta do último `Request::CheckRemoval`. `None` enquanto não chega.
    pub preexisting: Option<&'a Preexisting>,
    pub notices: &'a [String],
}

/// Arquivos dos torrents a remover que já estavam na pasta, pelo que "remover apagando" faz com eles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Preexisting {
    /// Escolhidos: são apagados junto com o resto.
    pub erased: Vec<PathBuf>,
    /// Fora da escolha: continuam no disco.
    pub kept: Vec<PathBuf>,
}

/// O que a pessoa pediu. Quem atende é o `app`.
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Preview(Source),
    /// A pessoa cancelou o que pediu em `Preview`: um magnet novo sai da lista.
    Abandon(Source),
    Add(Id, AddOptions),
    Pause(Id),
    Resume(Id),
    /// Verdadeiro apaga também os arquivos.
    Remove(Id, bool),
    CheckRemoval(Vec<Id>),
    ClearNotices,
    SelectFiles(Id, Vec<usize>),
    Verify(Id),
    MoveInQueue(Id, u32),
    Configure(Config),
    ShowDetails(Option<Id>),
    PickFolder,
    PickTorrents,
    OpenFolder(PathBuf),
}

/// Só o que é da interface: seleção, ordenação, filtro e diálogo aberto.
#[derive(Debug, Default)]
pub struct Screen {
    /// Pasta da pessoa, mostrada e aceita como `~`.
    pub home: Option<PathBuf>,
    fonts_ready: bool,
    /// Tema e "reduzir movimento" já aplicados ao egui.
    applied: Option<(Theme, bool)>,
    filter: String,
    state: Option<State>,
    sort: SortOrder,
    selection: Selection,
    view: ListView,
    bars: PieceBars,
    scroll: Scroll,
    dialog: Option<Dialog>,
    /// O diálogo fechou e o foco ainda não voltou para a lista.
    dialog_closed: bool,
    dialog_size: Vec2,
    /// Recado da própria tela, até a próxima ação.
    message: Option<String>,
    /// Torrents à espera do diálogo de adicionar, um de cada vez.
    queue: VecDeque<Source>,
    /// Qual está aberto e quantos vieram juntos.
    batch: (usize, usize),
    /// A última pasta escolhida vale para o próximo.
    last_dir: Option<String>,
    /// O último `Request::ShowDetails`.
    detailed: Option<Id>,
    details: DetailsPanel,
}

/// Lista filtrada e ordenada. Só é refeita quando a chave muda: ordenar 10.000 nomes a cada
/// quadro custaria mais que desenhar.
#[derive(Debug, Default)]
struct ListView {
    key: Option<(u64, usize, String, Option<State>, SortOrder)>,
    positions: Vec<usize>,
    ids: Vec<Id>,
    /// Quantos torrents em cada aba, sem o filtro por nome.
    counts: [usize; TABS.len()],
}

#[derive(Debug, Default)]
struct Scroll {
    offset: f32,
    height: f32,
    /// Linha que o teclado levou para fora da vista.
    reveal: Option<usize>,
}

/// Abaixo disto o painel de detalhe não cabe junto com a lista.
const SHORT_WINDOW: f32 = 420.0;

/// Abaixo disto a lateral mostra só ícone e conta, para o nome do torrent caber.
const WIDE_WINDOW: f32 = 1100.0;

const TABS: [(&str, Option<State>); 9] = [
    ("Todos", None),
    ("Baixando", Some(State::Downloading)),
    ("Semeando", Some(State::Seeding)),
    ("Na fila", Some(State::Queued)),
    ("Verificando", Some(State::Verifying)),
    ("Metadados", Some(State::FetchingMetadata)),
    ("Parados", Some(State::Stopped)),
    ("Concluídos", Some(State::Completed)),
    ("Com erro", Some(State::Failed)),
];

fn filter_id() -> egui::Id {
    egui::Id::unique("list-filter")
}

fn is_pausable(state: State) -> bool {
    matches!(
        state,
        State::Downloading | State::Seeding | State::Verifying | State::Queued
    )
}

fn is_resumable(torrent: &Summary) -> bool {
    matches!(
        torrent.state,
        State::Stopped | State::Completed | State::Failed
    ) && !torrent.awaiting_choice
}

impl Screen {
    /// Põe na fila do diálogo de adicionar: arquivos escolhidos, soltos, colados ou passados ao abrir.
    pub fn open(&mut self, sources: impl IntoIterator<Item = Source>) {
        for source in sources {
            if !self.queue.contains(&source) {
                self.queue.push_back(source);
                self.batch.1 += 1;
            }
        }
    }

    /// A resposta de `Request::PickFolder`.
    pub fn folder_picked(&mut self, dir: PathBuf) {
        let dir = paths::shorten(self.home.as_deref(), &dir);
        match &mut self.dialog {
            Some(Dialog::Add(dialog)) => dialog.folder_picked(dir),
            Some(Dialog::Settings(dialog)) => dialog.folder_picked(dir),
            _ => {}
        }
    }

    pub fn draw(&mut self, ui: &mut Ui, data: &FrameData) -> Vec<Request> {
        let config = match &self.dialog {
            Some(Dialog::Settings(settings)) => settings.config.clone(),
            _ => data.snapshot.config.clone(),
        };
        let applied = (config.theme, config.reduce_motion);
        if self.applied != Some(applied) {
            theme::apply(ui.ctx(), applied.0, applied.1);
            self.applied = Some(applied);
            ui.ctx().request_discard("new theme");
        }
        if !self.fonts_ready {
            // As famílias só existem no próximo passo; texto com elas agora seria pânico.
            theme::install_fonts(ui.ctx());
            self.fonts_ready = true;
            ui.ctx().request_discard("new fonts");
            return Vec::new();
        }

        let tokens = theme::tokens(config.theme);
        let mut requests = Vec::new();
        self.receive_drops(ui);
        self.refresh_view(data.snapshot);
        // O egui só libera o foco atrás do diálogo um quadro depois de ele sumir.
        if self.dialog_closed && ui.ctx().memory(|m| m.top_modal_layer().is_none()) {
            self.dialog_closed = false;
            // Com a seleção vazia, focar selecionaria o vizinho de quem acabou de ser removido.
            if !self.selection.ids.is_empty() {
                self.return_to_cursor(ui.ctx());
            }
        }
        if self.dialog.is_none() {
            self.keyboard(ui, data.snapshot, &mut requests);
        }
        let area = ui.max_rect();
        ui.painter().rect_filled(area, 0.0, tokens.background);
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        let strip = |height: f32, vertical: i8| {
            (
                height,
                Frame::new()
                    .fill(tokens.background)
                    .inner_margin(theme::margin(12, vertical)),
            )
        };
        let (height, frame) = strip(48.0, 10);
        Panel::top("toolbar")
            .exact_size(height)
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| self.toolbar(ui, tokens, data, &mut requests));
        let (height, frame) = strip(32.0, 0);
        Panel::bottom("status-bar")
            .exact_size(height)
            .resizable(false)
            .frame(frame)
            .show(ui, |ui| self.status_bar(ui, tokens, data));
        let wide = area.width() >= WIDE_WINDOW;
        Panel::left("states")
            .exact_size(if wide { 188.0 } else { 72.0 })
            .resizable(false)
            .frame(Frame::new().fill(tokens.background).inner_margin(8))
            .show(ui, |ui| self.sidebar(ui, tokens, !wide));
        // Sempre presente com a lista cheia, para ela não pular de tamanho a cada seleção.
        if !data.snapshot.torrents.is_empty() && area.height() >= SHORT_WINDOW {
            Panel::bottom("details")
                .exact_size((area.height() * 0.38).clamp(248.0, 304.0))
                .resizable(false)
                .show_separator_line(false)
                .frame(
                    Frame::new()
                        .fill(tokens.background)
                        .inner_margin(theme::margin(12, 8)),
                )
                .show(ui, |ui| self.details_panel(ui, tokens, data, &mut requests));
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(tokens.surface))
            .show(ui, |ui| self.central(ui, tokens, data, &mut requests));

        self.show_dialogs(ui, tokens, data, &mut requests);
        self.request_details(&mut requests);
        show_drop_hint(ui, tokens);
        requests
    }

    fn request_details(&mut self, requests: &mut Vec<Request>) {
        let only = self.selection.ids.iter().next().copied();
        let target = only.filter(|_| self.selection.ids.len() == 1);
        if target != self.detailed {
            self.detailed = target;
            requests.push(Request::ShowDetails(target));
        }
    }

    fn receive_drops(&mut self, ui: &Ui) {
        let dropped: Vec<PathBuf> = ui.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_owned())
                .collect()
        });
        if dropped.is_empty() {
            return;
        }
        let (torrents, others): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|path| {
            path.extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("torrent"))
        });
        self.message = others.first().map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            format!("“{name}” não é um arquivo .torrent e ficou de fora.")
        });
        self.open(torrents.into_iter().map(Source::File));
    }

    fn refresh_view(&mut self, snapshot: &Snapshot) {
        let key = Some((
            snapshot.serial,
            snapshot.torrents.len(),
            self.filter.clone(),
            self.state,
            self.sort,
        ));
        if self.view.key == key {
            return;
        }
        let positions = list::arrange(&snapshot.torrents, &self.filter, self.state, self.sort);
        let ids: Vec<Id> = positions
            .iter()
            .map(|position| snapshot.torrents[*position].id)
            .collect();
        let mut counts = [0; TABS.len()];
        for torrent in &snapshot.torrents {
            for (count, (_, state)) in counts.iter_mut().zip(TABS) {
                *count += usize::from(state.is_none_or(|state| state == torrent.state));
            }
        }
        self.selection.reconcile(&self.view.ids, &ids);
        self.view = ListView {
            key,
            positions,
            ids,
            counts,
        };
    }

    fn keyboard(&mut self, ui: &Ui, snapshot: &Snapshot, requests: &mut Vec<Request>) {
        let ctx = ui.ctx();
        let command = |key| ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, key));
        if command(Key::O) {
            requests.push(Request::PickTorrents);
        }
        if command(Key::Comma) {
            self.open_settings(snapshot);
            return;
        }
        if command(Key::F) {
            ctx.memory_mut(|memory| memory.request_focus(filter_id()));
            return;
        }
        if ctx.text_edit_focused() {
            return;
        }
        let pasted = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                Event::Paste(text) => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted {
            self.paste(&text);
        }
        if command(Key::A) {
            self.selection.all(&self.view.ids);
        }
        let erase = ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Delete)
                || i.consume_key(Modifiers::NONE, Key::Backspace)
        });
        if erase && !self.selection.ids.is_empty() {
            self.ask_removal();
            return;
        }
        // Com o foco num botão, espaço e setas são dele.
        let focused = ctx.memory(|memory| memory.focused());
        let list_focused = focused.is_none_or(|focused| {
            let on_row = |id: &Id| list::row_id(*id) == focused;
            self.selection.cursor.as_ref().is_some_and(on_row) || self.view.ids.iter().any(on_row)
        });
        if list_focused {
            self.move_cursor(ui, snapshot, requests);
        }
    }

    fn move_cursor(&mut self, ui: &Ui, snapshot: &Snapshot, requests: &mut Vec<Request>) {
        let ctx = ui.ctx();
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space)) {
            self.toggle_pause(snapshot, requests);
        }
        let Some(last) = self.view.ids.len().checked_sub(1) else {
            return;
        };
        let page = ((self.scroll.height / CONTROL_HEIGHT) as usize)
            .saturating_sub(1)
            .max(1);
        let current = self
            .selection
            .cursor
            .and_then(|cursor| self.view.ids.iter().position(|id| *id == cursor));
        let from = current.unwrap_or(0);
        let mut target = None;
        let extend = ctx.input_mut(|i| {
            let mut times = |key| i.count_and_consume_key(Modifiers::NONE, key);
            // Sem nada selecionado, a primeira seta seleciona onde o cursor já está.
            let down = times(Key::ArrowDown);
            let up = times(Key::ArrowUp);
            if down + up > 0 {
                target = Some(if self.selection.ids.is_empty() {
                    from
                } else {
                    (from + down).saturating_sub(up)
                });
            }
            for (key, destination) in [
                (Key::PageDown, from + page),
                (Key::PageUp, from.saturating_sub(page)),
                (Key::Home, 0),
                (Key::End, last),
            ] {
                if times(key) > 0 {
                    target = Some(destination);
                }
            }
            i.modifiers.shift
        });
        let Some(target) = target.map(|target| target.min(last)) else {
            return;
        };
        let id = self.view.ids[target];
        if extend {
            self.selection.extend(id, &self.view.ids);
        } else {
            self.selection.only(id);
        }
        self.return_to_cursor(ctx);
    }

    /// Linha fora da vista não é desenhada, e o egui tira o foco de quem não foi desenhado.
    fn return_to_cursor(&mut self, ctx: &egui::Context) {
        let cursor = self.selection.cursor;
        self.scroll.reveal = self.view.ids.iter().position(|id| Some(*id) == cursor);
        ctx.memory_mut(|memory| {
            // A seta já foi usada aqui: sem isto o egui também moveria o foco por ela.
            memory.move_focus(Default::default());
            if let Some(cursor) = self.selection.cursor {
                memory.request_focus(list::row_id(cursor));
            } else if let Some(focused) = memory.focused() {
                memory.surrender_focus(focused);
            }
        });
    }

    fn paste(&mut self, text: &str) {
        let magnets: Vec<Source> = text
            .lines()
            .map(str::trim)
            .filter(|line| {
                line.get(..8)
                    .is_some_and(|start| start.eq_ignore_ascii_case("magnet:?"))
            })
            .map(|magnet| Source::Magnet(magnet.to_owned()))
            .collect();
        self.message = magnets
            .is_empty()
            .then(|| "O que está copiado não é um magnet. Copie o link e tente de novo.".into());
        self.open(magnets);
    }

    fn open_settings(&mut self, snapshot: &Snapshot) {
        let settings = SettingsDialog::new(&snapshot.config, self.home.as_deref());
        self.dialog = Some(Dialog::Settings(Box::new(settings)));
    }

    fn ask_removal(&mut self) {
        self.dialog = Some(Dialog::Remove { erase: false });
    }

    fn selected_torrents<'a>(
        &'a self,
        snapshot: &'a Snapshot,
    ) -> impl Iterator<Item = &'a Summary> {
        // Pela vista, para os pedidos saírem na ordem que a pessoa vê.
        self.view
            .positions
            .iter()
            .filter_map(|position| snapshot.torrents.get(*position))
            .filter(|torrent| self.selection.ids.contains(&torrent.id))
    }

    fn pause(&mut self, snapshot: &Snapshot, requests: &mut Vec<Request>) {
        self.message = None;
        requests.extend(
            self.selected_torrents(snapshot)
                .filter(|torrent| is_pausable(torrent.state))
                .map(|torrent| Request::Pause(torrent.id)),
        );
    }

    fn resume(&mut self, snapshot: &Snapshot, requests: &mut Vec<Request>) {
        self.message = None;
        requests.extend(
            self.selected_torrents(snapshot)
                .filter(|torrent| is_resumable(torrent))
                .map(|torrent| Request::Resume(torrent.id)),
        );
    }

    /// Espaço: se algum anda, para todos; se nenhum anda, retoma todos.
    fn toggle_pause(&mut self, snapshot: &Snapshot, requests: &mut Vec<Request>) {
        let any_active = self
            .selected_torrents(snapshot)
            .any(|torrent| is_pausable(torrent.state));
        if any_active {
            self.pause(snapshot, requests);
        } else {
            self.resume(snapshot, requests);
        }
    }

    fn toolbar(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        data: &FrameData,
        requests: &mut Vec<Request>,
    ) {
        let snapshot = data.snapshot;
        let mut can_pause = false;
        let mut can_resume = false;
        if !self.selection.ids.is_empty() {
            for torrent in self.selected_torrents(snapshot) {
                can_pause |= is_pausable(torrent.state);
                can_resume |= is_resumable(torrent);
            }
        }
        ui.spacing_mut().item_spacing.x = 8.0;
        ui.horizontal(|ui| {
            // Lista vazia já traz os dois botões no meio da tela.
            if !snapshot.torrents.is_empty() {
                self.entry_buttons(ui, tokens, requests);
                let (divider, _) =
                    ui.allocate_exact_size(Vec2::new(1.0, CONTROL_HEIGHT), Sense::hover());
                ui.painter().vline(
                    divider.center().x,
                    divider.y_range().shrink(4.0),
                    (1.0, tokens.border),
                );
                let subtle = |ui: &mut Ui, enabled, icon, text| {
                    ui.add_enabled_ui(enabled, |ui| {
                        button(ui, tokens, Emphasis::Subtle, icon, text, false)
                    })
                    .inner
                    .clicked()
                };
                if subtle(ui, can_resume, icons::RESUME, "Retomar") {
                    self.resume(snapshot, requests);
                }
                if subtle(ui, can_pause, icons::PAUSE, "Pausar") {
                    self.pause(snapshot, requests);
                }
                let has_selection = !self.selection.ids.is_empty();
                if subtle(ui, has_selection, icons::REMOVE, "Remover") {
                    self.ask_removal();
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let width = (ui.available_width() - CONTROL_HEIGHT - 8.0).clamp(0.0, 260.0);
                in_order(ui, |ui| {
                    if !snapshot.torrents.is_empty() {
                        let filter = filter_input(
                            ui,
                            tokens,
                            filter_id(),
                            icons::FILTER,
                            "Filtrar por nome",
                            &mut self.filter,
                            width,
                        );
                        if filter.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                            self.filter.clear();
                            self.refresh_view(snapshot);
                            self.return_to_cursor(ui.ctx());
                        }
                    }
                    if button(
                        ui,
                        tokens,
                        Emphasis::Subtle,
                        icons::SETTINGS,
                        "Ajustes",
                        true,
                    )
                    .clicked()
                    {
                        self.open_settings(snapshot);
                    }
                });
            });
        });
    }

    fn entry_buttons(&mut self, ui: &mut Ui, tokens: &Tokens, requests: &mut Vec<Request>) {
        let open = button(
            ui,
            tokens,
            Emphasis::Primary,
            icons::OPEN,
            "Abrir .torrent",
            false,
        );
        if open.clicked() {
            self.message = None;
            requests.push(Request::PickTorrents);
        }
        let paste = button(
            ui,
            tokens,
            Emphasis::Regular,
            icons::MAGNET,
            "Colar magnet",
            false,
        );
        if paste.clicked() {
            // A resposta volta como `Event::Paste`, o mesmo caminho do Cmd/Ctrl+V.
            ui.ctx().send_viewport_cmd(ViewportCommand::RequestPaste);
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, tokens: &Tokens, icon_only: bool) {
        ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
            node.set_role(Role::TabList);
            node.set_label("Estados");
        });
        ui.spacing_mut().item_spacing.y = 2.0;
        for ((text, state), count) in TABS.into_iter().zip(self.view.counts) {
            let mark = state.map_or((icons::ALL, tokens.text_2), |state| {
                list::state_mark(state, tokens)
            });
            let selected = self.state == state;
            if tab(ui, tokens, mark, text, count, selected, icon_only).clicked() {
                self.state = state;
            }
        }
    }

    fn central(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        data: &FrameData,
        requests: &mut Vec<Request>,
    ) {
        if data.snapshot.torrents.is_empty() {
            self.empty_list(ui, tokens, requests);
            return;
        }
        // A barra de rolagem ocupa lugar: cabeçalho e linhas usam a mesma largura.
        let width = ui.available_width() - ui.spacing().scroll.bar_width;
        if let Some(sort) = list::header(ui, tokens, self.sort, width) {
            self.sort = sort;
        }
        if self.view.positions.is_empty() {
            self.no_results(ui, tokens);
            return;
        }
        self.rows(ui, tokens, data.snapshot);
    }

    fn rows(&mut self, ui: &mut Ui, tokens: &Tokens, snapshot: &Snapshot) {
        let total = self.view.positions.len();
        let mut scrollable = ScrollArea::vertical()
            .id_salt("list")
            .auto_shrink(false)
            .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysVisible);
        let height = ui.available_height();
        if let Some(index) = self.scroll.reveal.take() {
            let top = index as f32 * CONTROL_HEIGHT;
            let current = self.scroll.offset;
            let new_offset = current.clamp((top + CONTROL_HEIGHT - height).max(0.0), top);
            if new_offset != current {
                scrollable = scrollable.vertical_scroll_offset(new_offset);
            }
        }
        let (ids, positions) = (&self.view.ids, &self.view.positions);
        let (selection, bars) = (&mut self.selection, &mut self.bars);
        let reduce_motion = self.applied.is_some_and(|(_, reduce_motion)| reduce_motion);
        bars.begin_frame();
        let list_id = ui.unique_id().with("grid");
        let mut return_to_cursor = false;
        let output = ui
            .scope_builder(UiBuilder::new().scope_id(list_id), |ui| {
                ui.ctx().accesskit_node_builder(ui.unique_id(), |node| {
                    node.set_role(Role::Grid);
                    node.set_label("Torrents");
                    node.set_row_count(total);
                    node.set_multiselectable();
                });
                scrollable.show_rows(ui, CONTROL_HEIGHT, total, |ui, visible| {
                    // O Tab entra pela linha do cursor ou, se ela não está à vista, pela primeira,
                    // que devolve o foco ao cursor: as teclas agem nele.
                    let first = visible.start;
                    let cursor = selection
                        .cursor
                        .and_then(|cursor| ids[visible.clone()].iter().position(|id| *id == cursor))
                        .map_or(first, |position| first + position);
                    for index in visible {
                        let Some(torrent) = snapshot.torrents.get(positions[index]) else {
                            continue;
                        };
                        let data = Row {
                            torrent,
                            position: index,
                            selected: selection.ids.contains(&torrent.id),
                            focusable: index == cursor,
                        };
                        let response = list::row(ui, tokens, bars, &data, reduce_motion);
                        if response.clicked() {
                            let modifiers = ui.input(|i| i.modifiers);
                            if modifiers.shift {
                                selection.extend(torrent.id, ids);
                            } else if modifiers.command {
                                selection.toggle(torrent.id);
                            } else {
                                selection.only(torrent.id);
                            }
                            response.request_focus();
                        } else if response.gained_focus() {
                            // Sem direção, foi o leitor de tela que escolheu esta linha.
                            let by_tab = response.focused_via() != Some(FocusDirection::None);
                            let target = selection.cursor.filter(|_| by_tab).unwrap_or(torrent.id);
                            if selection.ids.is_empty() || selection.cursor != Some(target) {
                                selection.only(target);
                            }
                            return_to_cursor = target != torrent.id;
                        }
                    }
                })
            })
            .inner;
        self.scroll.offset = output.state.clamped_offset().y;
        self.scroll.height = output.inner_rect.height();
        if return_to_cursor {
            self.return_to_cursor(ui.ctx());
            // Sem mostrar nem anunciar o foco na linha de passagem.
            ui.ctx().request_discard("focus back to the cursor");
        }
    }

    fn empty_list(&mut self, ui: &mut Ui, tokens: &Tokens, requests: &mut Vec<Request>) {
        middle(ui, 176.0, |ui| {
            dry_bar(ui, tokens);
            ui.add_space(24.0);
            heading(ui, tokens, "Nenhum torrent na lista");
            ui.add_space(6.0);
            ui.label(
                RichText::new("Abra um arquivo .torrent ou cole um magnet para começar a baixar.")
                    .color(tokens.text_2),
            );
            ui.add_space(20.0);
            // Centra os dois botões juntos: a largura deles só se conhece depois de desenhar.
            let id = ui.unique_id().with("buttons");
            let width = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(272.0);
            ui.allocate_ui(Vec2::new(width, CONTROL_HEIGHT), |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    self.entry_buttons(ui, tokens, requests);
                    let used = ui.min_rect().width();
                    if used != width {
                        ui.data_mut(|data| data.insert_temp(id, used));
                        ui.ctx().request_discard("buttons width");
                    }
                });
            });
        });
    }

    fn no_results(&mut self, ui: &mut Ui, tokens: &Tokens) {
        let tab = TABS
            .iter()
            .find(|(_, state)| *state == self.state)
            .map_or("Todos", |(text, _)| text);
        let filter = self.filter.trim().to_owned();
        let explanation = match (filter.is_empty(), self.state) {
            (true, _) => format!("Nenhum torrent está em “{tab}” agora."),
            (false, None) => format!("Nenhum nome contém “{filter}”."),
            (false, Some(_)) => format!("Nenhum nome em “{tab}” contém “{filter}”."),
        };
        middle(ui, 112.0, |ui| {
            heading(ui, tokens, "Nada por aqui");
            ui.add_space(6.0);
            let galley = components::truncated_text(
                ui,
                &explanation,
                theme::body(),
                tokens.text_2,
                ui.available_width() - 48.0,
            );
            ui.label(galley);
            ui.add_space(20.0);
            let show = button(
                ui,
                tokens,
                Emphasis::Regular,
                icons::CLEAR,
                "Mostrar todos",
                false,
            );
            if show.clicked() {
                self.filter.clear();
                self.state = None;
            }
        });
    }

    fn status_bar(&mut self, ui: &mut Ui, tokens: &Tokens, data: &FrameData) {
        let snapshot = data.snapshot;
        let config = &snapshot.config;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let mut flow = |icon, color, name: &str, value: u64, limit: Option<u32>| {
                let limit = limit.map_or_else(
                    || "sem limite".to_owned(),
                    |limit| format!("limite {}", format::rate(limit.into())),
                );
                // Largura fixa: o número muda a cada meio segundo e o resto não pode andar.
                let (area, response) =
                    ui.allocate_exact_size(Vec2::new(104.0, CONTROL_HEIGHT), Sense::hover());
                let text = format::rate(value);
                response.widget_info(|| {
                    WidgetInfo::labeled(Role::Status, true, format!("{name}: {text}, {limit}"))
                });
                let center = egui::pos2(area.left() + 8.0, area.center().y);
                components::draw_icon(ui, center, icon, color);
                ui.painter().text(
                    egui::pos2(area.left() + 22.0, area.center().y),
                    egui::Align2::LEFT_CENTER,
                    text,
                    theme::strong_number(),
                    tokens.text,
                );
                ui.label(
                    RichText::new(limit)
                        .font(theme::caption())
                        .color(tokens.text_2),
                );
                ui.add_space(18.0);
            };
            flow(
                icons::DOWNLOADING,
                tokens.turquoise_text,
                "Descida",
                snapshot.down_rate,
                config.down_limit,
            );
            flow(
                icons::SEEDING,
                tokens.seeding,
                "Subida",
                snapshot.up_rate,
                config.up_limit,
            );
            if config.network.port != 0 {
                ui.label(
                    RichText::new(format!("Porta {}", config.network.port))
                        .font(theme::caption())
                        .color(tokens.text_2),
                );
                ui.add_space(18.0);
            }
            let own_message = self.message.as_deref();
            let recent: Vec<&str> = own_message
                .into_iter()
                .chain(data.notices.iter().rev().map(String::as_str))
                .collect();
            match recent[..] {
                [] => {
                    let selected = self.selection.ids.len();
                    if selected > 1 {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(format!("{selected} selecionados"))
                                    .font(theme::caption())
                                    .color(tokens.text),
                            );
                        });
                    }
                }
                [only] => {
                    if notice(ui, tokens, only).clicked() {
                        self.open_notices(data);
                    }
                }
                [last, ref others @ ..] => {
                    let text = format!("{last} (e mais {})", others.len());
                    if notice(ui, tokens, &text).clicked() {
                        self.open_notices(data);
                    }
                }
            }
        });
    }

    /// O recado da própria tela não vai para a lista: ele some na próxima ação.
    fn open_notices(&mut self, data: &FrameData) {
        if !data.notices.is_empty() {
            self.dialog = Some(Dialog::Notices);
        }
    }
}

pub(crate) fn heading(ui: &mut Ui, tokens: &Tokens, text: &str) {
    ui.label(
        RichText::new(text)
            .font(theme::heading())
            .color(tokens.text),
    );
}

/// Enquanto a pessoa arrasta um arquivo por cima da janela.
fn show_drop_hint(ui: &Ui, tokens: &Tokens) {
    if ui.input(|i| i.raw.hovered_files.is_empty()) {
        return;
    }
    let layer = LayerId::new(Order::Foreground, egui::Id::unique("drop-hint"));
    let painter = ui.ctx().layer_painter(layer);
    let area = ui.ctx().content_rect();
    painter.rect_filled(area, 0.0, theme::BACKDROP);
    let galley = painter.layout_no_wrap(
        "Solte o .torrent para adicionar".to_owned(),
        theme::heading(),
        tokens.text,
    );
    let card = egui::Rect::from_center_size(area.center(), galley.size() + Vec2::new(48.0, 32.0));
    painter.rect(
        card,
        theme::RADIUS,
        tokens.surface,
        (2.0, tokens.turquoise_text),
        egui::StrokeKind::Inside,
    );
    painter.galley(card.min + Vec2::new(24.0, 16.0), galley, tokens.text);
}

/// Coluna centrada na área que sobra. `height` é a do conteúdo.
fn middle(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui)) {
    // Um pouco acima do centro exato, que aos olhos parece baixo.
    let spare = (ui.available_height() - height).max(0.0) * 0.45;
    ui.add_space(spare);
    ui.vertical_centered(content);
}

/// O canal antes da primeira água. Enfeite: não entra na árvore de acessibilidade.
fn dry_bar(ui: &mut Ui, tokens: &Tokens) {
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(piece_bar::CELLS as f32 * 7.0 + 2.0, 32.0),
        Sense::hover(),
    );
    piece_bar::draw_dry(ui.painter(), area, tokens);
}
