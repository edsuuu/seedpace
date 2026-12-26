//! Diálogos: adicionar, remover, ajustes e a lista de avisos.

use std::path::{Path, PathBuf};

use egui::{Align, Frame, Key, Layout, Modal, Modifiers, RichText, Spinner, Ui, UiKind, Vec2};
use seedpace_core::{
    AddOptions, Config, Error, Id, Preview, Snapshot, Source, State, Summary, Theme, format, path,
};

use crate::{
    FrameData, Preexisting, Request, Screen,
    components::{self, Emphasis, button, checkbox, in_order, scrollable, text_input},
    icons,
    paths::{expand, shorten},
    theme::{self, CONTROL_HEIGHT, Tokens},
    tree::{FileTree, ROW_HEIGHT},
};

#[derive(Debug)]
pub(crate) enum Dialog {
    Remove { erase: bool },
    Settings(Box<SettingsDialog>),
    Add(Box<AddDialog>),
    Notices,
}

#[derive(Debug)]
pub(crate) struct AddDialog {
    source: Source,
    /// `Request::Preview` já saiu; só daqui em diante `FrameData::preview` é deste diálogo.
    requested: bool,
    preview: Option<Result<Box<LoadedPreview>, Error>>,
    dir: String,
    stopped: bool,
    at_top: bool,
    use_existing: bool,
    /// O pedido que está sendo atendido.
    pending: Option<AddOptions>,
    /// A última recusa e o pedido que ela recusou: mudar a pasta ou os arquivos a apaga.
    rejection: Option<(AddOptions, Error)>,
    /// A prévia acabou de chegar e o teclado ainda não foi para o "Adicionar".
    focus: bool,
}

#[derive(Debug)]
struct LoadedPreview {
    preview: Preview,
    tree: FileTree,
    checked: Vec<bool>,
}

impl AddDialog {
    pub(crate) fn new(source: Source, dir: String) -> Self {
        Self {
            source,
            requested: false,
            preview: None,
            dir,
            stopped: false,
            at_top: false,
            use_existing: false,
            pending: None,
            rejection: None,
            focus: true,
        }
    }

    pub(crate) fn folder_picked(&mut self, dir: String) {
        self.dir = dir;
    }

    fn request(&self, loaded: &LoadedPreview, home: Option<&Path>) -> AddOptions {
        let all = loaded.checked.iter().all(|is_checked| *is_checked);
        let selected = || {
            loaded
                .preview
                .files
                .iter()
                .zip(&loaded.checked)
                .filter(|(_, is_checked)| **is_checked)
                .map(|(file, _)| file.index)
                .collect()
        };
        AddOptions {
            dir: expand(home, self.dir.trim()),
            files: (!all).then(selected),
            stopped: self.stopped,
            at_top: self.at_top,
            use_existing: self.use_existing,
        }
    }

    /// Cancelar um magnet novo também o tira da lista: quem desistiu não pediu para baixar.
    fn abandon(&self, requests: &mut Vec<Request>) {
        if matches!(self.source, Source::Magnet(_)) {
            requests.push(Request::Abandon(self.source.clone()));
        }
    }
}

#[derive(Debug)]
pub(crate) struct SettingsDialog {
    /// Cópia que a pessoa edita. O tema dela já vale, para ver antes de salvar.
    pub(crate) config: Config,
    before: Config,
    dir: String,
    maximum: String,
    down_rate: String,
    up_rate: String,
    ratio_target: String,
    port: String,
    error: Option<String>,
    pending: bool,
}

impl SettingsDialog {
    pub(crate) fn new(config: &Config, home: Option<&Path>) -> Self {
        let limit = |limit: Option<u32>| {
            limit.map_or_else(String::new, |limit| format::bytes(limit.into()))
        };
        Self {
            config: config.clone(),
            before: config.clone(),
            dir: shorten(home, &config.default_dir),
            maximum: config.max_downloading.to_string(),
            down_rate: limit(config.down_limit),
            up_rate: limit(config.up_limit),
            ratio_target: config
                .ratio_target
                .map_or_else(String::new, |ratio_target| {
                    ratio_target.to_string().replace('.', ",")
                }),
            port: match config.network.port {
                0 => String::new(),
                port => port.to_string(),
            },
            error: None,
            pending: false,
        }
    }

    pub(crate) fn folder_picked(&mut self, dir: String) {
        self.dir = dir;
    }

    /// O que a pessoa digitou, já como configuração. Quem recusa valor fora da faixa é o motor.
    fn to_config(&self, home: Option<&Path>) -> Result<Config, String> {
        let limit = |name: &str, text: &str| -> Result<Option<u32>, String> {
            let text = text.trim();
            if text.is_empty() || text == "0" {
                return Ok(None);
            }
            let bytes = format::parse_bytes(text).map_err(|error| format!("{name}: {error}"))?;
            u32::try_from(bytes)
                .map(Some)
                .map_err(|_| format!("{name}: passa de 4 GiB/s"))
        };
        let mut config = self.config.clone();
        // O texto intocado mantém o caminho como estava, que pode não caber em texto.
        if self.dir != shorten(home, &self.before.default_dir) {
            config.default_dir = expand(home, self.dir.trim());
        }
        config.max_downloading =
            self.maximum.trim().parse().map_err(|_| {
                "Downloads ao mesmo tempo: digite um número a partir de 1.".to_owned()
            })?;
        config.down_limit = limit("Limite de descida", &self.down_rate)?;
        config.up_limit = limit("Limite de subida", &self.up_rate)?;
        let ratio_target = self.ratio_target.trim().replace(',', ".");
        config.ratio_target = if ratio_target.is_empty() {
            None
        } else {
            let parsed = ratio_target.parse().map_err(|_| {
                "Semear até o ratio: digite um número, como 1,5, ou deixe vazio.".to_owned()
            })?;
            Some(parsed)
        };
        let port = self.port.trim();
        config.network.port = if port.is_empty() {
            0
        } else {
            port.parse()
                .map_err(|_| "Porta: digite um número até 65535, ou deixe vazio.".to_owned())?
        };
        Ok(config)
    }
}

/// O que um diálogo precisa saber do mundo.
struct DialogContext<'a> {
    tokens: &'a Tokens,
    data: &'a FrameData<'a>,
    home: Option<&'a Path>,
}

impl Screen {
    pub(crate) fn show_dialogs(
        &mut self,
        ui: &mut Ui,
        tokens: &Tokens,
        data: &FrameData,
        requests: &mut Vec<Request>,
    ) {
        self.open_next(data.snapshot);
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let width: f32 = match dialog {
            Dialog::Remove { .. } => 440.0,
            Dialog::Settings(_) => 536.0,
            Dialog::Add(_) | Dialog::Notices => 560.0,
        };
        // Formulário só fecha por botão ou Esc: um clique fora não pode jogar fora o que foi digitado.
        let form = matches!(dialog, Dialog::Settings(_) | Dialog::Add(_));
        let esc = form && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        let home = self.home.clone();
        let context = DialogContext {
            tokens,
            data,
            home: home.as_deref(),
        };
        let frame = Frame::new()
            .fill(tokens.surface)
            .stroke((1.0, tokens.control_border))
            .corner_radius(theme::RADIUS)
            .inner_margin(24);
        let janela = Modal::new(egui::Id::unique("dialog"))
            .backdrop_color(theme::BACKDROP)
            .frame(frame)
            .show(ui.ctx(), |ui| {
                ui.set_width(width.min(ui.ctx().content_rect().width() - 64.0));
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
                match &mut dialog {
                    Dialog::Remove { erase } => self.confirm_removal(ui, &context, erase, requests),
                    Dialog::Settings(settings) => {
                        draw_settings(ui, &context, settings, esc, requests)
                    }
                    Dialog::Add(add) => draw_add(ui, &context, add, self.batch, esc, requests),
                    Dialog::Notices => draw_notices(ui, &context, requests),
                }
            });
        // Quando o conteúdo muda de tamanho o egui só o recentraliza no quadro seguinte, e não o pede.
        let size = janela.response.rect.size();
        if size != self.dialog_size {
            self.dialog_size = size;
            ui.ctx().request_repaint();
        }
        let closed = janela.inner || (!form && janela.should_close());
        if !closed {
            self.dialog = Some(dialog);
            return;
        }
        if let Dialog::Add(add) = &dialog {
            self.last_dir = Some(add.dir.clone());
        }
        self.dialog_closed = true;
        ui.ctx().request_repaint();
    }

    /// O próximo torrent da fila abre quando não há outro diálogo na frente.
    fn open_next(&mut self, snapshot: &Snapshot) {
        if self.dialog.is_some() {
            return;
        }
        let Some(source) = self.queue.pop_front() else {
            self.batch = (0, 0);
            return;
        };
        self.batch.0 += 1;
        let saved_dir = match source {
            Source::Pending(id) => snapshot
                .torrents
                .iter()
                .find(|torrent| torrent.id == id)
                .filter(|torrent| !torrent.dir.as_os_str().is_empty())
                .map(|torrent| shorten(self.home.as_deref(), &torrent.dir)),
            _ => None,
        };
        let dir = saved_dir
            .or_else(|| self.last_dir.clone())
            .unwrap_or_else(|| shorten(self.home.as_deref(), &snapshot.config.default_dir));
        self.dialog = Some(Dialog::Add(Box::new(AddDialog::new(source, dir))));
    }

    /// Devolve se o diálogo terminou.
    fn confirm_removal(
        &mut self,
        ui: &mut Ui,
        context: &DialogContext,
        erase: &mut bool,
        requests: &mut Vec<Request>,
    ) -> bool {
        let DialogContext { tokens, data, home } = *context;
        let selected: Vec<&Summary> = self.selected_torrents(data.snapshot).collect();
        // Quem estava selecionado pode ter saído da lista com o diálogo aberto.
        let Some(first) = selected.first() else {
            return true;
        };
        let question = match selected.len() {
            1 => "Remover este torrent?".to_owned(),
            count => format!("Remover {count} torrents?"),
        };
        dialog_title(ui, tokens, &question);
        ui.add_space(12.0);
        if selected.len() == 1 {
            truncated_line(ui, &first.name, theme::emphasis(), tokens.text);
            ui.add_space(2.0);
            if !first.dir.as_os_str().is_empty() {
                let dir = shorten(home, &first.dir);
                truncated_line(ui, &dir, theme::number(), tokens.text_2);
            }
            ui.add_space(8.0);
        }
        let leaves = if selected.len() == 1 {
            "Ele sai"
        } else {
            "Eles saem"
        };
        let files_note = if *erase {
            "."
        } else {
            ". Os arquivos já baixados ficam na pasta."
        };
        ui.label(RichText::new(format!("{leaves} da lista{files_note}")).color(tokens.text_2));
        ui.add_space(12.0);
        let ids: Vec<Id> = selected.iter().map(|torrent| torrent.id).collect();
        let toggled = checkbox(ui, tokens, erase, "Apagar também os arquivos").changed();
        if toggled && *erase {
            requests.push(Request::CheckRemoval(ids.clone()));
        }
        // No quadro do clique, `preexisting` ainda é a resposta de antes.
        let preexisting = data.preexisting.filter(|_| !toggled);
        if *erase {
            ui.add_space(8.0);
            erase_warning(ui, tokens, home, preexisting);
        }
        ui.add_space(24.0);
        let confirm = if *erase {
            "Remover e apagar"
        } else {
            "Remover"
        };
        // Apagar só depois de a pessoa poder ver o que sai e o que fica.
        let ready = !*erase || preexisting.is_some();
        let (remove, cancel) = dialog_footer(ui, tokens, icons::REMOVE, confirm, ready);
        if remove {
            self.message = None;
            requests.extend(ids.into_iter().map(|id| Request::Remove(id, *erase)));
        }
        remove || cancel
    }
}

fn erase_warning(
    ui: &mut Ui,
    tokens: &Tokens,
    home: Option<&Path>,
    preexisting: Option<&Preexisting>,
) {
    let Some(Preexisting { erased, kept }) = preexisting else {
        ui.label(RichText::new("Conferindo os arquivos da pasta…").color(tokens.text_2));
        return;
    };
    let notice = "Os arquivos deste torrent serão apagados do disco. Não dá para desfazer.";
    ui.label(RichText::new(notice).color(tokens.verifying));
    let phrases = [
        "arquivo que já estava na pasta também será apagado",
        "arquivos que já estavam na pasta também serão apagados",
    ];
    list_files(ui, tokens, home, erased, phrases, tokens.error);
    let phrases = [
        "arquivo que já estava na pasta não foi escolhido e fica",
        "arquivos que já estavam na pasta não foram escolhidos e ficam",
    ];
    list_files(ui, tokens, home, kept, phrases, tokens.text_2);
}

/// A contagem com a frase e os caminhos. Nada se a lista for vazia.
fn list_files(
    ui: &mut Ui,
    tokens: &Tokens,
    home: Option<&Path>,
    files: &[PathBuf],
    [one, many]: [&str; 2],
    color: egui::Color32,
) {
    if files.is_empty() {
        return;
    }
    let phrase = if files.len() == 1 { one } else { many };
    ui.add_space(8.0);
    ui.label(RichText::new(format!("{} {phrase}:", files.len())).color(color));
    ui.add_space(4.0);
    // Altura em linhas inteiras: nada aparece pela metade. Quatro, para as duas listas caberem.
    scrollable(ui, tokens, phrase, (4.0 * 18.0, 18.0), |ui, area| {
        area.show_rows(ui, 18.0, files.len(), |ui, visible| {
            for file in &files[visible] {
                ui.allocate_ui(Vec2::new(ui.available_width(), 18.0), |ui| {
                    ui.set_height(18.0);
                    truncated_line(ui, &shorten(home, file), theme::number(), tokens.text);
                });
            }
        })
    });
}

fn draw_add(
    ui: &mut Ui,
    context: &DialogContext,
    dialog: &mut AddDialog,
    (current, total): (usize, usize),
    esc: bool,
    requests: &mut Vec<Request>,
) -> bool {
    let DialogContext { tokens, data, .. } = *context;
    if !dialog.requested {
        dialog.requested = true;
        requests.push(Request::Preview(dialog.source.clone()));
    } else if dialog.preview.is_none() {
        dialog.preview = data
            .preview
            .map(|preview| preview.clone().map(load_preview));
    }
    if let Some(request) = &dialog.pending
        && let Some(reply) = data.reply
    {
        match reply {
            Ok(()) => return true,
            Err(error) => {
                dialog.rejection = Some((request.clone(), error.clone()));
                dialog.pending = None;
            }
        }
    }

    let title = match &dialog.preview {
        Some(Err(_)) => "Não deu para abrir",
        _ => "Adicionar torrent",
    };
    dialog_title(ui, tokens, title);
    if total > 1 {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("{current} de {total}"))
                .font(theme::caption())
                .color(tokens.text_2),
        );
    }
    ui.add_space(12.0);
    match dialog.preview.take() {
        None => wait_for_preview(ui, context, dialog, esc, requests),
        Some(Err(error)) => {
            truncated_line(
                ui,
                &source_name(&dialog.source),
                theme::emphasis(),
                tokens.text,
            );
            ui.add_space(8.0);
            error_text(ui, tokens, &error.to_string());
            dialog.preview = Some(Err(error));
            ui.add_space(24.0);
            let close = ui
                .with_layout(Layout::right_to_left(Align::Min), |ui| {
                    let close =
                        button(ui, tokens, Emphasis::Regular, icons::CLEAR, "Fechar", false);
                    focus_on_open(ui, &close);
                    close.clicked()
                })
                .inner;
            if close || esc {
                dialog.abandon(requests);
            }
            close || esc
        }
        Some(Ok(mut loaded)) => {
            let done = form(ui, context, dialog, &mut loaded, esc, requests);
            dialog.preview = Some(Ok(loaded));
            done
        }
    }
}

fn load_preview(preview: Preview) -> Box<LoadedPreview> {
    let paths: Vec<&Path> = preview
        .files
        .iter()
        .map(|file| file.path.as_path())
        .collect();
    Box::new(LoadedPreview {
        tree: FileTree::build(&paths),
        checked: vec![true; preview.files.len()],
        preview,
    })
}

fn source_name(source: &Source) -> String {
    match source {
        Source::File(path) => path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        ),
        Source::Magnet(magnet) => magnet.clone(),
        Source::Pending(id) => id.to_string(),
    }
}

fn wait_for_preview(
    ui: &mut Ui,
    context: &DialogContext,
    dialog: &AddDialog,
    esc: bool,
    requests: &mut Vec<Request>,
) -> bool {
    let DialogContext { tokens, data, .. } = *context;
    let magnet = matches!(dialog.source, Source::Magnet(_));
    truncated_line(
        ui,
        &source_name(&dialog.source),
        theme::emphasis(),
        tokens.text,
    );
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        // Girar é o sinal de que ainda há trabalho na rede; ler um arquivo é na hora.
        if magnet && !data.snapshot.config.reduce_motion {
            ui.add(Spinner::new().size(16.0).color(tokens.turquoise_text));
        }
        let waiting_text = if magnet {
            "Buscando a lista de arquivos com os pares. Pode demorar."
        } else {
            "Lendo o torrent…"
        };
        ui.label(RichText::new(waiting_text).color(tokens.text_2));
    });
    ui.add_space(24.0);
    let (mut cancel, mut keep) = (false, false);
    dialog_buttons(ui, |ui| {
        let text = if magnet { "Cancelar busca" } else { "Cancelar" };
        let cancel_button = button(ui, tokens, Emphasis::Regular, icons::CLEAR, text, false);
        cancel = cancel_button.clicked();
        if magnet {
            let searching = button(
                ui,
                tokens,
                Emphasis::Regular,
                icons::QUEUED,
                "Deixar buscando",
                false,
            );
            focus_on_open(ui, &searching);
            keep = searching.clicked();
        }
        focus_on_open(ui, &cancel_button);
    });
    if cancel || esc {
        dialog.abandon(requests);
    }
    cancel || esc || keep
}

fn form(
    ui: &mut Ui,
    context: &DialogContext,
    dialog: &mut AddDialog,
    loaded: &mut LoadedPreview,
    esc: bool,
    requests: &mut Vec<Request>,
) -> bool {
    let DialogContext { tokens, data, home } = *context;
    let busy = dialog.pending.is_some();
    let width = ui.available_width();
    truncated_line(ui, &loaded.preview.name, theme::emphasis(), tokens.text);
    ui.add_space(2.0);
    let count = loaded.preview.files.len();
    ui.label(
        RichText::new(format!(
            "{} em {count} {}",
            format::bytes(loaded.preview.total),
            if count == 1 { "arquivo" } else { "arquivos" }
        ))
        .font(theme::caption())
        .color(tokens.text_2),
    );
    if already_listed(data.snapshot, loaded.preview.id) {
        ui.add_space(2.0);
        ui.label(
            RichText::new("Este torrent já está na lista: adicionar de novo não o duplica.")
                .font(theme::caption())
                .color(tokens.verifying),
        );
    }
    ui.add_space(12.0);

    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Salvar em").color(tokens.text));
            let field_width = (ui.available_width() - 112.0).max(80.0);
            text_input(
                ui,
                tokens,
                "Salvar em",
                "Pasta de destino",
                &mut dialog.dir,
                field_width,
            );
            let choose = button(
                ui,
                tokens,
                Emphasis::Regular,
                icons::OPEN_FOLDER,
                "Escolher…",
                false,
            );
            if choose.clicked() {
                requests.push(Request::PickFolder);
            }
        });
    });
    ui.add_space(6.0);
    let dir = expand(home, dialog.dir.trim());
    let mut destination = path::destination(&dir, &loaded.preview);
    if loaded.preview.root.is_none()
        && let Some(only) = loaded.preview.files.first()
    {
        destination = destination.join(&only.path);
    }
    let goes_to = if dialog.dir.trim().is_empty() {
        "Escolha a pasta de destino.".to_owned()
    } else {
        format!("Vai para {}", shorten(home, &destination))
    };
    truncated_line(ui, &goes_to, theme::number(), tokens.text_2);
    ui.add_space(12.0);

    let rejection = dialog
        .rejection
        .clone()
        .filter(|(rejected, _)| {
            let now = dialog.request(loaded, home);
            (&rejected.dir, &rejected.files) == (&now.dir, &now.files)
        })
        .map(|(_, error)| error);
    if rejection.is_none() {
        dialog.use_existing = false;
    }

    // O que sobra da janela depois do resto do diálogo. O aviso de arquivos existentes ocupa parte.
    let used = if rejection.is_some() { 496.0 } else { 370.0 };
    let height =
        (ui.ctx().content_rect().height() - used).clamp(2.0 * ROW_HEIGHT, 9.0 * ROW_HEIGHT);
    ui.add_enabled_ui(!busy, |ui| {
        let changed = Frame::new()
            .stroke((1.0, tokens.border))
            .corner_radius(theme::RADIUS)
            .inner_margin(4)
            .show(ui, |ui| {
                ui.set_width(width - 10.0);
                let checked = &loaded.checked;
                let files = &loaded.preview.files;
                loaded.tree.show(
                    ui,
                    tokens,
                    height,
                    |position| checked[position],
                    |inside| {
                        format::bytes(inside.iter().map(|position| files[*position].size).sum())
                    },
                )
            })
            .inner;
        if let Some((positions, value)) = changed {
            for position in positions {
                loaded.checked[position] = value;
            }
        }
    });
    ui.add_space(6.0);
    let selected = || {
        loaded
            .preview
            .files
            .iter()
            .zip(&loaded.checked)
            .filter(|(_, is_checked)| **is_checked)
            .map(|(file, _)| file.size)
    };
    let sum_text = format!(
        "Escolhidos: {} de {count}, {} de {}",
        selected().count(),
        format::bytes(selected().sum()),
        format::bytes(loaded.preview.total)
    );
    let none_selected = selected().count() == 0;
    ui.label(
        RichText::new(sum_text)
            .font(theme::caption())
            .color(if none_selected {
                tokens.error
            } else {
                tokens.text
            }),
    );
    ui.add_space(10.0);
    ui.add_enabled_ui(!busy, |ui| {
        ui.horizontal(|ui| {
            checkbox(ui, tokens, &mut dialog.stopped, "Adicionar parado");
            ui.add_space(12.0);
            checkbox(ui, tokens, &mut dialog.at_top, "No topo da fila");
        });
    });

    if let Some(error) = &rejection {
        ui.add_space(12.0);
        show_rejection(ui, context, error, &destination, &mut dialog.use_existing);
    }

    ui.add_space(20.0);
    let dead_end = matches!(
        rejection,
        Some(Error::FileLarger { .. } | Error::DestinationOwned { .. })
    );
    let needs_confirmation =
        matches!(rejection, Some(Error::DestinationOccupied { .. })) && !dialog.use_existing;
    let ready = !busy
        && !none_selected
        && !dialog.dir.trim().is_empty()
        && !dead_end
        && !needs_confirmation;
    let (mut add, mut cancel) = (false, false);
    dialog_buttons(ui, |ui| {
        let text = if busy { "Adicionando…" } else { "Adicionar" };
        let cancel_button = ui
            .add_enabled_ui(!busy, |ui| {
                button(
                    ui,
                    tokens,
                    Emphasis::Regular,
                    icons::CLEAR,
                    "Cancelar",
                    false,
                )
            })
            .inner;
        let confirm_button = ui
            .add_enabled_ui(ready, |ui| {
                button(ui, tokens, Emphasis::Primary, icons::ADD, text, false)
            })
            .inner;
        // Adicionar não sobrescreve nada sem confirmação: pode ser o que o Enter faz.
        if dialog.focus && ready {
            confirm_button.request_focus();
            dialog.focus = false;
        } else {
            focus_on_open(
                ui,
                if ready {
                    &confirm_button
                } else {
                    &cancel_button
                },
            );
        }
        add = confirm_button.clicked();
        cancel = cancel_button.clicked() || (esc && !busy);
    });
    if add {
        let request = dialog.request(loaded, home);
        dialog.pending = Some(request.clone());
        dialog.rejection = rejection.map(|error| (request.clone(), error));
        requests.push(Request::Add(loaded.preview.id, request));
    }
    if cancel {
        dialog.abandon(requests);
    }
    cancel
}

fn already_listed(snapshot: &Snapshot, id: Id) -> bool {
    snapshot.torrents.iter().any(|torrent| {
        torrent.id == id && !torrent.awaiting_choice && torrent.state != State::FetchingMetadata
    })
}

fn show_rejection(
    ui: &mut Ui,
    context: &DialogContext,
    error: &Error,
    destination: &Path,
    use_existing: &mut bool,
) {
    let DialogContext { tokens, data, home } = *context;
    let existing = match error {
        Error::DestinationOccupied { existing } => existing,
        Error::FileLarger { path } => {
            error_text(
                ui,
                tokens,
                &format!(
                    "{} já existe e é maior que o do torrent. O Seedpace não corta arquivo seu: escolha outra pasta.",
                    shorten(home, path)
                ),
            );
            return;
        }
        Error::DestinationOwned { path, owner } => {
            let name = data
                .snapshot
                .torrents
                .iter()
                .find(|torrent| torrent.id == *owner)
                .map_or_else(|| owner.to_string(), |torrent| torrent.name.clone());
            error_text(
                ui,
                tokens,
                &format!(
                    "{} já é do torrent “{name}”. Escolha outra pasta.",
                    shorten(home, path)
                ),
            );
            return;
        }
        other => {
            error_text(ui, tokens, &other.to_string());
            return;
        }
    };
    Frame::new()
        .stroke((1.0, tokens.verifying))
        .corner_radius(theme::RADIUS)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let count = existing.len();
            let explanation = if count == 1 {
                "Já existe 1 arquivo com esse nome no destino:".to_owned()
            } else {
                format!("Já existem {count} arquivos com esses nomes no destino:")
            };
            ui.label(RichText::new(explanation).color(tokens.verifying));
            ui.add_space(4.0);
            // O motor devolve o caminho sem links; o mostrado pode ter vindo digitado com eles.
            let name = "Arquivos que já existem no destino";
            scrollable(ui, tokens, name, (48.0, 16.0), |ui, area| {
                area.show_rows(ui, 16.0, count, |ui, visible| {
                    for file in &existing[visible] {
                        let relative = file.strip_prefix(destination).unwrap_or(file);
                        truncated_line(ui, &shorten(home, relative), theme::number(), tokens.text);
                    }
                })
            });
            ui.add_space(8.0);
            checkbox(
                ui,
                tokens,
                use_existing,
                "Usar os arquivos que já estão aqui",
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new("Cada pedaço é conferido; o que não bater é baixado por cima.")
                    .font(theme::caption())
                    .color(tokens.text_2),
            );
        });
}

fn draw_settings(
    ui: &mut Ui,
    context: &DialogContext,
    settings: &mut SettingsDialog,
    esc: bool,
    requests: &mut Vec<Request>,
) -> bool {
    let DialogContext { tokens, data, home } = *context;
    if settings.pending
        && let Some(reply) = data.reply
    {
        settings.pending = false;
        match reply {
            Ok(()) => return true,
            Err(error) => settings.error = Some(error.to_string()),
        }
    }
    dialog_title(ui, tokens, "Ajustes");
    ui.add_space(16.0);
    let label = |ui: &mut Ui, text: &str| {
        let (area, _) =
            ui.allocate_exact_size(Vec2::new(192.0, CONTROL_HEIGHT), egui::Sense::hover());
        let galley = ui
            .painter()
            .layout_no_wrap(text.to_owned(), theme::body(), tokens.text);
        components::centered_text(ui, area.left(), area, galley, tokens.text);
    };
    ui.spacing_mut().interact_size.y = CONTROL_HEIGHT;
    ui.horizontal(|ui| {
        label(ui, "Pasta padrão");
        let width = (ui.available_width() - 112.0).max(80.0);
        let dir = text_input(ui, tokens, "Pasta padrão", "", &mut settings.dir, width);
        focus_on_open(ui, &dir);
        let choose = button(
            ui,
            tokens,
            Emphasis::Regular,
            icons::OPEN_FOLDER,
            "Escolher…",
            false,
        );
        if choose.clicked() {
            requests.push(Request::PickFolder);
        }
    });
    for (name, hint, text) in [
        ("Downloads ao mesmo tempo", "3", &mut settings.maximum),
        (
            "Limite de descida por segundo",
            "sem limite; ex.: 2M",
            &mut settings.down_rate,
        ),
        (
            "Limite de subida por segundo",
            "sem limite; ex.: 500K",
            &mut settings.up_rate,
        ),
        (
            "Semear até o ratio",
            "sem meta; ex.: 1,5",
            &mut settings.ratio_target,
        ),
        ("Porta", "sorteada", &mut settings.port),
    ] {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            label(ui, name);
            text_input(ui, tokens, name, hint, text, 168.0);
        });
    }
    ui.add_space(6.0);
    let network = &mut settings.config.network;
    ui.horizontal(|ui| {
        label(ui, "Descoberta de pares");
        checkbox(ui, tokens, &mut network.dht, "DHT");
        ui.add_space(8.0);
        checkbox(ui, tokens, &mut network.lsd, "Rede local (LSD)");
        ui.add_space(8.0);
        checkbox(ui, tokens, &mut network.upnp, "UPnP no roteador");
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.add_space(192.0 + 8.0);
        ui.label(
            RichText::new("Porta e descoberta valem ao reabrir o Seedpace.")
                .font(theme::caption())
                .color(tokens.text_2),
        );
    });
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        label(ui, "Aparência");
        let mut light = settings.config.theme == Theme::Light;
        checkbox(ui, tokens, &mut light, "Tema claro");
        settings.config.theme = if light { Theme::Light } else { Theme::Dark };
        ui.add_space(8.0);
        checkbox(
            ui,
            tokens,
            &mut settings.config.reduce_motion,
            "Reduzir movimento",
        );
    });
    if let Some(error) = &settings.error {
        ui.add_space(12.0);
        error_text(ui, tokens, error);
    }
    ui.add_space(24.0);
    let (save, cancel) = dialog_footer(ui, tokens, icons::COMPLETED, "Salvar", !settings.pending);
    if save {
        match settings.to_config(home) {
            Ok(config) => {
                settings.error = None;
                settings.pending = true;
                requests.push(Request::Configure(config));
            }
            Err(error) => settings.error = Some(error),
        }
    }
    cancel || esc
}

fn draw_notices(ui: &mut Ui, context: &DialogContext, requests: &mut Vec<Request>) -> bool {
    let DialogContext { tokens, data, .. } = *context;
    dialog_title(ui, tokens, "Avisos");
    ui.add_space(12.0);
    if data.notices.is_empty() {
        ui.label(RichText::new("Nenhum aviso.").color(tokens.text_2));
    }
    let height = (ui.ctx().content_rect().height() - 220.0).max(80.0);
    scrollable(ui, tokens, "Lista de avisos", (height, 18.0), |ui, area| {
        area.show(ui, |ui| {
            for notice in data.notices.iter().rev() {
                ui.add(egui::Label::new(RichText::new(notice).color(tokens.text)).wrap());
                ui.add_space(10.0);
            }
        })
    });
    ui.add_space(16.0);
    let (clear, close) = dialog_buttons(ui, |ui| {
        let clear = button(
            ui,
            tokens,
            Emphasis::Subtle,
            icons::REMOVE,
            "Limpar avisos",
            false,
        );
        let close = button(ui, tokens, Emphasis::Regular, icons::CLEAR, "Fechar", false);
        focus_on_open(ui, &close);
        (clear.clicked(), close.clicked())
    });
    if clear {
        requests.push(Request::ClearNotices);
    }
    clear || close
}

fn error_text(ui: &mut Ui, tokens: &Tokens, text: &str) {
    scrollable(ui, tokens, "Mensagem de erro", (96.0, 18.0), |ui, area| {
        area.show(ui, |ui| {
            ui.add(egui::Label::new(RichText::new(text).color(tokens.error)).wrap());
        })
    });
}

/// Uma linha, cortada no meio se não couber, inteira na dica.
fn truncated_line(ui: &mut Ui, text: &str, font: egui::FontId, color: egui::Color32) {
    let width = ui.available_width();
    let galley = components::truncated_text(ui, text, font, color, width);
    let truncated = galley.job.text != text;
    let response = ui.label(galley);
    if truncated {
        response.on_hover_text(text);
    }
}

fn dialog_title(ui: &mut Ui, tokens: &Tokens, text: &str) {
    // O papel de diálogo é do egui, no nó de fora; faltam o nome e o aviso de que o resto espera.
    let janela = ui
        .stack()
        .iter()
        .find(|layer| layer.kind() == Some(UiKind::Modal))
        .map(|layer| layer.unique_id);
    if let Some(janela) = janela {
        ui.ctx().accesskit_node_builder(janela, |node| {
            node.set_label(text);
            node.set_modal();
        });
    }
    crate::heading(ui, tokens, text);
}

/// Os botões do fim do diálogo, encostados à direita.
fn dialog_buttons<R>(ui: &mut Ui, buttons: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
        in_order(ui, buttons)
    })
    .inner
}

/// Devolve se a pessoa confirmou e se cancelou.
fn dialog_footer(
    ui: &mut Ui,
    tokens: &Tokens,
    icon: char,
    confirm: &str,
    ready: bool,
) -> (bool, bool) {
    dialog_buttons(ui, |ui| {
        let cancel_button = button(
            ui,
            tokens,
            Emphasis::Regular,
            icons::CLEAR,
            "Cancelar",
            false,
        );
        let confirm_button = ui
            .add_enabled_ui(ready, |ui| {
                button(ui, tokens, Emphasis::Primary, icon, confirm, false)
            })
            .inner;
        focus_on_open(ui, &cancel_button);
        (confirm_button.clicked(), cancel_button.clicked())
    })
}

/// Põe o teclado dentro do diálogo. Enter sem querer não pode confirmar nada que apague.
fn focus_on_open(ui: &Ui, response: &egui::Response) {
    let focused = ui.memory(|memory| memory.focused());
    let inside = focused
        .and_then(|focused| ui.ctx().read_response(focused))
        .is_some_and(|response| response.layer_id == ui.layer_id());
    if !inside {
        response.request_focus();
    }
}
