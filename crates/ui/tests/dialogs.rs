//! Adicionar, remover, ajustes, avisos e o painel de detalhe, com teclado e leitor de tela.

mod support;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

use egui::{DroppedFile, Event, HoveredFile, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use seedpace_core::{AddOptions, Error, Id, Source, State, Theme};
use seedpace_ui::{Preexisting, Request};
use support::{Window, details, open, preview, requests, session, torrent};

const WINDOW: [f32; 2] = [1280.0, 800.0];
const MIN_WINDOW: [f32; 2] = [960.0, 600.0];

fn open_dialog(janela: &mut Window, sources: Vec<Source>) {
    janela.state_mut().screen.open(sources);
    janela.run();
}

fn file(name: &str) -> Source {
    Source::File(PathBuf::from(name))
}

/// A prévia chegou.
fn answer_preview(janela: &mut Window) {
    janela.state_mut().preview = Some(Ok(preview()));
    janela.run();
}

fn add_options() -> AddOptions {
    AddOptions {
        dir: PathBuf::from("Downloads"),
        ..AddOptions::default()
    }
}

fn dialog_label(janela: &Window) -> Option<String> {
    janela
        .query_by_role(Role::Dialog)
        .and_then(|dialog| dialog.accesskit_node().label())
}

fn shows(janela: &Window, text: &str) -> bool {
    janela.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn add_requests_the_preview_shows_the_final_folder_and_enter_confirms() {
    let mut janela = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    open_dialog(&mut janela, vec![file("fotos.torrent")]);
    assert_eq!(
        requests(&mut janela),
        [Request::Preview(file("fotos.torrent"))]
    );
    assert!(shows(&janela, "Lendo o torrent"));

    answer_preview(&mut janela);
    assert_eq!(dialog_label(&janela).as_deref(), Some("Adicionar torrent"));
    let destination = Path::new("Downloads").join("fotos-da-serra");
    assert!(shows(
        &janela,
        &format!("Vai para {}", destination.display())
    ));
    assert!(shows(&janela, "Escolhidos: 3 de 3"));
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new());

    janela.key_press(Key::Enter);
    janela.run();
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, add_options())]
    );
    assert!(shows(&janela, "Adicionando"));
    janela.state_mut().reply = Some(Ok(()));
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn unchecking_a_dir_takes_its_files_out_of_the_total_and_the_request() {
    let mut janela = open(vec![], Theme::Dark, WINDOW, 1.0);
    open_dialog(&mut janela, vec![file("fotos.torrent")]);
    answer_preview(&mut janela);
    requests(&mut janela);
    janela.get_by_label("dia 2/").click();
    janela.run();
    assert!(shows(&janela, "Escolhidos: 2 de 3"));
    janela.get_by_label("Adicionar parado").click();
    janela.get_by_label("No topo da fila").click();
    janela.run();
    janela.get_by_label("Adicionar").click();
    janela.run();
    let expected = AddOptions {
        files: Some(vec![0, 1]),
        stopped: true,
        at_top: true,
        ..add_options()
    };
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, expected)]
    );
}

#[test]
fn existing_files_require_the_checkbox_before_going_on() {
    let mut janela = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    open_dialog(&mut janela, vec![file("fotos.torrent")]);
    answer_preview(&mut janela);
    janela.key_press(Key::Enter);
    janela.run();
    requests(&mut janela);
    janela.state_mut().reply = Some(Err(Error::DestinationOccupied {
        existing: vec![PathBuf::from("Downloads/fotos-da-serra/trilha.raw")],
    }));
    janela.run();
    janela.state_mut().reply = None;
    janela.run();
    assert!(shows(&janela, "Já existe 1 arquivo"));
    assert!(shows(&janela, "trilha.raw"));
    let checked = janela.get_by_label("Usar os arquivos que já estão aqui");
    assert_eq!(
        checked.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    assert!(
        janela
            .get_by_label("Adicionar")
            .accesskit_node()
            .is_disabled()
    );

    checked.click();
    janela.run();
    janela.get_by_label("Adicionar").click();
    janela.run();
    let expected = AddOptions {
        use_existing: true,
        ..add_options()
    };
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, expected)]
    );
}

#[test]
fn larger_file_and_owned_destination_block_until_the_folder_changes() {
    let owner = torrent(9, "outro-torrent", State::Stopped);
    let rejections = [
        (
            Error::FileLarger {
                path: PathBuf::from("Downloads/fotos-da-serra/trilha.raw"),
            },
            "é maior que o do torrent",
        ),
        (
            Error::DestinationOwned {
                path: PathBuf::from("Downloads/fotos-da-serra/trilha.raw"),
                owner: owner.id,
            },
            "já é do torrent “outro-torrent”",
        ),
    ];
    for (rejection, phrase) in rejections {
        let mut janela = open(vec![owner.clone()], Theme::Dark, WINDOW, 1.0);
        open_dialog(&mut janela, vec![file("fotos.torrent")]);
        answer_preview(&mut janela);
        janela.get_by_label("Adicionar").click();
        janela.run();
        janela.state_mut().reply = Some(Err(rejection));
        janela.run();
        assert!(shows(&janela, phrase), "{phrase}");
        assert!(
            janela
                .get_by_label("Adicionar")
                .accesskit_node()
                .is_disabled()
        );
        assert!(
            janela
                .query_by_label("Usar os arquivos que já estão aqui")
                .is_none()
        );
        janela
            .get_by_role_and_label(Role::TextInput, "Salvar em")
            .focus();
        janela.run();
        janela.event(Event::Text("x".into()));
        janela.run();
        assert!(
            !shows(&janela, phrase),
            "the rejection was about the other folder"
        );
        assert!(
            !janela
                .get_by_label("Adicionar")
                .accesskit_node()
                .is_disabled()
        );
    }
}

#[test]
fn rejected_torrent_shows_the_reason() {
    let mut janela = open(vec![], Theme::Dark, WINDOW, 1.0);
    open_dialog(&mut janela, vec![file("ruim.torrent")]);
    janela.state_mut().preview = Some(Err(Error::InvalidTorrent("não é bencode".into())));
    janela.run();
    assert_eq!(dialog_label(&janela).as_deref(), Some("Não deu para abrir"));
    assert!(shows(&janela, "torrent inválido: não é bencode"));
    janela.key_press(Key::Enter);
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn several_at_once_open_one_at_a_time_and_a_repeated_one_enters_once() {
    let mut janela = open(vec![], Theme::Dark, WINDOW, 1.0);
    let sources = vec![
        file("um.torrent"),
        file("dois.torrent"),
        file("um.torrent"),
        file("tres.torrent"),
    ];
    open_dialog(&mut janela, sources);
    for (current, name) in ["um.torrent", "dois.torrent", "tres.torrent"]
        .iter()
        .enumerate()
    {
        assert_eq!(requests(&mut janela), [Request::Preview(file(name))]);
        assert!(shows(&janela, &format!("{} de 3", current + 1)));
        janela.state_mut().preview = None;
        janela.key_press(Key::Escape);
        janela.run();
    }
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn canceling_a_magnet_search_abandons_it_and_leaving_it_searching_does_not() {
    let magnet = Source::Magnet("magnet:?xt=urn:btih:00ff".into());
    for (button, expected) in [
        ("Cancelar busca", vec![Request::Abandon(magnet.clone())]),
        ("Deixar buscando", vec![]),
    ] {
        let mut janela = open(vec![], Theme::Dark, WINDOW, 1.0);
        // Sem o giro, que pede quadro novo para sempre.
        janela.state_mut().snapshot.config.reduce_motion = true;
        open_dialog(&mut janela, vec![magnet.clone()]);
        requests(&mut janela);
        janela.get_by_label(button).click();
        janela.run();
        assert_eq!(requests(&mut janela), expected, "{button}");
        assert!(janela.query_by_role(Role::Dialog).is_none());
    }
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        Err("the screen does not read files".into())
    }
}

#[test]
fn dropping_on_the_window_opens_the_torrents_and_tells_what_was_left_out() {
    let mut janela = open(vec![], Theme::Dark, WINDOW, 1.0);
    janela
        .input_mut()
        .hovered_files
        .push(HoveredFile::default());
    janela.step();
    let dropped = ["a.TORRENT", "foto.jpg"].map(|name| Arc::new(Dropped(name.into())) as _);
    janela.input_mut().hovered_files.clear();
    janela.input_mut().dropped_files.extend(dropped);
    janela.run();
    assert_eq!(requests(&mut janela), [Request::Preview(file("a.TORRENT"))]);
    janela.key_press(Key::Escape);
    janela.run();
    assert!(shows(&janela, "“foto.jpg” não é um arquivo .torrent"));
}

#[test]
fn remove_and_erase_shows_what_stays_before_allowing_confirmation() {
    let torrents = vec![torrent(1, "um", State::Seeding)];
    let id = torrents[0].id;
    let mut janela = open(torrents, Theme::Dark, MIN_WINDOW, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press(Key::Delete);
    janela.run();
    let checkbox = janela.get_by_label("Apagar também os arquivos");
    assert_eq!(
        checkbox.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    checkbox.click();
    janela.run();
    assert_eq!(requests(&mut janela), [Request::CheckRemoval(vec![id])]);
    let confirm = janela.get_by_label("Remover e apagar");
    assert!(confirm.accesskit_node().is_disabled());

    janela.state_mut().preexisting = Some(Preexisting {
        erased: vec![],
        kept: vec![PathBuf::from("Downloads/um/notas.txt")],
    });
    janela.run();
    assert!(shows(&janela, "não foi escolhido e fica"));
    assert!(shows(&janela, "notas.txt"));
    janela.get_by_label("Remover e apagar").click();
    janela.run();
    assert_eq!(requests(&mut janela), [Request::Remove(id, true)]);
}

#[test]
fn remove_and_erase_warns_about_preexisting_files_that_also_go() {
    for (count, notice) in [
        (1, "1 arquivo que já estava na pasta também será apagado"),
        (
            3,
            "3 arquivos que já estavam na pasta também serão apagados",
        ),
    ] {
        let torrents = vec![torrent(1, "album", State::Seeding)];
        let mut janela = open(torrents, Theme::Dark, MIN_WINDOW, 1.0);
        janela.key_press(Key::ArrowDown);
        janela.key_press(Key::Delete);
        janela.run();
        janela.get_by_label("Apagar também os arquivos").click();
        janela.run();
        janela.state_mut().preexisting = Some(Preexisting {
            erased: (1..=count)
                .map(|number| PathBuf::from(format!("Downloads/album/meu-{number}.txt")))
                .collect(),
            kept: vec![],
        });
        janela.run();
        assert!(shows(&janela, "Os arquivos deste torrent serão apagados"));
        assert!(shows(&janela, notice), "{notice}");
        assert!(shows(&janela, "meu-1.txt"));
        assert!(!shows(&janela, "Seedpace baixou"));
        assert!(!shows(&janela, "Os baixados"));
    }
}

#[test]
fn settings_save_what_was_typed_and_show_the_rejection() {
    let mut janela = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    janela.run();
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new());
    let mut type_into = |field: &str, text: &str| {
        janela.get_by_label(field).focus();
        janela.run();
        janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
        janela.event(Event::Text(text.into()));
        janela.run();
    };
    type_into("Limite de descida por segundo", "2M");
    type_into("Semear até o ratio", "1,5");
    type_into("Porta", "4253");
    type_into("Downloads ao mesmo tempo", "muitos");
    janela.get_by_label("Salvar").click();
    janela.run();
    assert!(shows(&janela, "digite um número"));
    assert_eq!(requests(&mut janela), []);

    janela.get_by_label("Downloads ao mesmo tempo").focus();
    janela.run();
    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.event(Event::Text("5".into()));
    janela.run();
    janela.get_by_label("DHT").click();
    janela.get_by_label("Salvar").click();
    janela.run();
    let mut expected = janela.state().snapshot.config.clone();
    expected.max_downloading = 5;
    expected.down_limit = Some(2 << 20);
    expected.ratio_target = Some(1.5);
    expected.network.port = 4253;
    expected.network.dht = true;
    assert_eq!(requests(&mut janela), [Request::Configure(expected)]);

    janela.state_mut().reply = Some(Err(Error::Engine("não serve".into())));
    janela.run();
    assert!(shows(&janela, "não serve"));
    assert_eq!(dialog_label(&janela).as_deref(), Some("Ajustes"));
    janela.state_mut().reply = None;
    janela.get_by_label("Salvar").click();
    janela.run();
    janela.state_mut().reply = Some(Ok(()));
    janela.run();
    assert!(janela.query_by_role(Role::Dialog).is_none());
}

#[test]
fn notice_opens_in_full_and_can_be_cleared() {
    let mut janela = open(session(), Theme::Dark, MIN_WINDOW, 1.0);
    janela.state_mut().notices = vec!["estes arquivos não foram apagados:\n  a: negado".into()];
    janela.run();
    janela.get_by_role(Role::Alert).click();
    janela.run();
    assert_eq!(dialog_label(&janela).as_deref(), Some("Avisos"));
    janela.get_by_label("Limpar avisos").click();
    janela.run();
    assert_eq!(requests(&mut janela), [Request::ClearNotices]);
}

#[test]
fn details_follow_the_selection() {
    let torrents = vec![
        torrent(1, "um", State::Downloading),
        torrent(2, "dois", State::Stopped),
    ];
    let ids: Vec<Id> = torrents.iter().map(|torrent| torrent.id).collect();
    let mut janela = open(torrents, Theme::Dark, WINDOW, 1.0);
    let take_requests = |janela: &mut Window| std::mem::take(&mut janela.state_mut().requests);
    take_requests(&mut janela);
    janela.key_press(Key::ArrowDown);
    janela.run();
    assert_eq!(
        take_requests(&mut janela),
        [Request::ShowDetails(Some(ids[0]))]
    );
    janela.key_press(Key::ArrowDown);
    janela.run();
    assert_eq!(
        take_requests(&mut janela),
        [Request::ShowDetails(Some(ids[1]))]
    );
    janela.key_press_modifiers(Modifiers::COMMAND, Key::A);
    janela.run();
    assert_eq!(take_requests(&mut janela), [Request::ShowDetails(None)]);
    assert!(shows(&janela, "2 torrents selecionados"));
}

#[test]
fn each_state_tells_what_is_happening_and_offers_what_can_be_done() {
    let all = session();
    let cases = [
        (
            State::Downloading,
            false,
            "Baixando",
            vec!["Abrir pasta", "Verificar de novo", "Subir na fila"],
        ),
        (
            State::Seeding,
            false,
            "Semeando",
            vec!["Abrir pasta", "Verificar de novo"],
        ),
        (
            State::Queued,
            false,
            "Começa quando houver vaga",
            vec!["Para o topo da fila"],
        ),
        (
            State::Verifying,
            false,
            "Conferindo cada pedaço",
            vec!["Abrir pasta"],
        ),
        (
            State::Stopped,
            false,
            "Retomar continua",
            vec!["Verificar de novo"],
        ),
        (
            State::Completed,
            false,
            "Não está enviando",
            vec!["Abrir pasta"],
        ),
        (
            State::Failed,
            false,
            "a pasta de destino não existe mais",
            vec!["Tentar de novo"],
        ),
        (
            State::FetchingMetadata,
            false,
            "Pedindo a lista de arquivos",
            vec!["Cancelar busca"],
        ),
        (
            State::Stopped,
            true,
            "Falta escolher onde salvar",
            vec!["Escolher pasta e arquivos"],
        ),
    ];
    for (state, awaiting, phrase, actions) in cases {
        let torrent = all
            .iter()
            .find(|torrent| {
                torrent.state == state && torrent.awaiting_choice == awaiting && torrent.peers > 0
            })
            .unwrap()
            .clone();
        check_details(torrent, phrase, &actions);
    }
    let stuck = all
        .iter()
        .find(|torrent| torrent.peers == 0)
        .unwrap()
        .clone();
    check_details(stuck, "desça na fila ou pause", &["Descer na fila"]);
}

fn check_details(torrent: seedpace_core::Summary, phrase: &str, actions: &[&str]) {
    let mut janela = open(vec![torrent.clone()], Theme::Dark, MIN_WINDOW, 1.0);
    janela.state_mut().details = Some((torrent.id, details(&torrent)));
    janela.key_press(Key::ArrowDown);
    janela.run();
    assert!(shows(&janela, phrase), "{phrase}");
    for action in actions {
        assert!(
            janela.query_by_label(action).is_some(),
            "{phrase}: missing {action}"
        );
    }
    assert!(janela.query_by_role(Role::ProgressIndicator).is_some());
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new(), "{phrase}");
}

#[test]
fn large_bar_counts_the_pieces_and_files_change_by_keyboard() {
    let torrent = torrent(1, "fotos-da-serra", State::Downloading);
    let id = torrent.id;
    let mut janela = open(vec![torrent.clone()], Theme::Dark, WINDOW, 1.0);
    janela.state_mut().details = Some((id, details(&torrent)));
    janela.key_press(Key::ArrowDown);
    janela.run();
    let bar = janela.get_by_role(Role::ProgressIndicator);
    assert_eq!(
        bar.accesskit_node().label().as_deref(),
        Some("67 de 160 pedaços")
    );
    requests(&mut janela);
    janela.get_by_label("dia 2/").focus();
    janela.run();
    janela.key_press(Key::Space);
    janela.run();
    assert_eq!(
        requests(&mut janela),
        [Request::SelectFiles(id, vec![0, 1])]
    );
}

#[test]
fn choosing_folder_and_files_opens_the_dialog_of_the_pending_magnet() {
    let mut pending = torrent(1, "cartilha", State::Stopped);
    pending.awaiting_choice = true;
    pending.dir = PathBuf::new();
    let id = pending.id;
    let mut janela = open(vec![pending], Theme::Dark, WINDOW, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.run();
    requests(&mut janela);
    janela.get_by_label("Escolher pasta e arquivos").click();
    janela.run();
    assert_eq!(
        requests(&mut janela),
        [Request::Preview(Source::Pending(id))]
    );
}

#[test]
fn home_is_shown_and_accepted_as_a_tilde() {
    let mut janela = open(vec![], Theme::Dark, WINDOW, 1.0);
    let home = Path::new("casa").join("de").join("alguem");
    janela.state_mut().screen.home = Some(home.clone());
    janela.state_mut().snapshot.config.default_dir = home.join("Downloads");
    open_dialog(&mut janela, vec![file("fotos.torrent")]);
    answer_preview(&mut janela);
    let destination = Path::new("~").join("Downloads").join("fotos-da-serra");
    assert!(shows(
        &janela,
        &format!("Vai para {}", destination.display())
    ));
    requests(&mut janela);
    janela.key_press(Key::Enter);
    janela.run();
    let expected = AddOptions {
        dir: home.join("Downloads"),
        ..AddOptions::default()
    };
    assert_eq!(
        requests(&mut janela),
        [Request::Add(preview().id, expected)]
    );
}

/// Nove arquivos em `dir`, com nomes que dizem o número.
fn nine(dir: &str) -> Vec<PathBuf> {
    (1..=9)
        .map(|number| Path::new(dir).join(format!("meu-{number}.txt")))
        .collect()
}

/// Leva o foco por Tab até a área que rola e devolve se chegou.
fn tab_to(janela: &mut Window, role: Role) -> bool {
    for _ in 0..12 {
        let focused = janela.query_all_by_role(role).any(|node| node.is_focused());
        if focused {
            return true;
        }
        janela.key_press(Key::Tab);
        janela.run();
    }
    false
}

/// Com o foco na lista de nove, cada tecla mostra o que promete e o foco não sai dela.
fn walk_the_nine(janela: &mut Window) {
    assert!(shows(janela, "meu-1.txt") && !shows(janela, "meu-9.txt"));
    for (key, shown, hidden) in [
        (Key::End, "meu-9.txt", "meu-1.txt"),
        (Key::Home, "meu-1.txt", "meu-9.txt"),
        (Key::PageDown, "meu-6.txt", "meu-1.txt"),
        (Key::PageUp, "meu-1.txt", "meu-6.txt"),
    ] {
        janela.key_press(key);
        janela.run();
        assert!(shows(janela, shown), "{key:?} did not show {shown}");
        assert!(!shows(janela, hidden), "{key:?} left {hidden}");
    }
    for number in 1..=9 {
        let name = format!("meu-{number}.txt");
        let mut arrows = 0;
        while !shows(janela, &name) {
            arrows += 1;
            assert!(arrows < 9, "the arrows never reach {name}");
            janela.key_press(Key::ArrowDown);
            janela.run();
        }
    }
    janela.key_press(Key::ArrowUp);
    janela.run();
    let mut areas = janela.query_all_by_role(Role::ScrollView);
    assert!(
        areas.any(|node| node.is_focused()),
        "the focus left the list"
    );
}

#[test]
fn remove_and_erase_shows_every_name_by_keyboard_alone() {
    let torrents = vec![torrent(1, "album", State::Seeding)];
    let mut janela = open(torrents, Theme::Dark, MIN_WINDOW, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.key_press(Key::Delete);
    janela.run();
    assert!(tab_to(&mut janela, Role::CheckBox));
    janela.key_press(Key::Space);
    janela.run();
    janela.state_mut().preexisting = Some(Preexisting {
        erased: nine("Downloads/album"),
        kept: vec![],
    });
    janela.run();

    assert!(tab_to(&mut janela, Role::ScrollView));
    let name = "arquivos que já estavam na pasta também serão apagados";
    assert!(janela.get_by_label(name).is_focused());
    assert_eq!(janela.unnamed_widgets(), Vec::<String>::new());
    walk_the_nine(&mut janela);
}

#[test]
fn existing_files_in_the_add_dialog_scroll_by_keyboard() {
    let mut janela = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    open_dialog(&mut janela, vec![file("fotos.torrent")]);
    answer_preview(&mut janela);
    janela.key_press(Key::Enter);
    janela.run();
    janela.state_mut().reply = Some(Err(Error::DestinationOccupied {
        existing: nine("Downloads/fotos-da-serra"),
    }));
    janela.run();
    janela.state_mut().reply = None;
    janela.run();
    assert!(tab_to(&mut janela, Role::ScrollView));
    walk_the_nine(&mut janela);
}

#[test]
fn long_error_scrolls_by_keyboard_and_a_short_one_is_no_tab_stop() {
    for (rows, scrolls) in [(1, false), (40, true)] {
        let mut janela = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
        open_dialog(&mut janela, vec![file("ruim.torrent")]);
        let reason = "motivo\n".repeat(rows);
        janela.state_mut().preview = Some(Err(Error::InvalidTorrent(reason)));
        janela.run();
        assert_eq!(tab_to(&mut janela, Role::ScrollView), scrolls);
        if !scrolls {
            continue;
        }
        let top = |janela: &Window| janela.get_by_label_contains("motivo").rect().top();
        let before = top(&janela);
        janela.key_press(Key::End);
        janela.run();
        assert!(top(&janela) < before, "End did not scroll the error");
    }
}

#[test]
fn long_notices_scroll_by_keyboard() {
    let mut janela = open(session(), Theme::Dark, MIN_WINDOW, 1.0);
    janela.state_mut().notices = (1..=60).map(|n| format!("aviso de número {n}")).collect();
    janela.run();
    janela.get_by_role(Role::Alert).click();
    janela.run();
    assert!(tab_to(&mut janela, Role::ScrollView));
    let top = |janela: &Window| janela.get_by_label("aviso de número 60").rect().top();
    let before = top(&janela);
    janela.key_press(Key::PageDown);
    janela.run();
    assert!(top(&janela) < before, "PageDown did not scroll the notices");
}

/// Nome de quem tem o foco depois de cada Tab.
fn tab_path(janela: &mut Window, count: usize) -> Vec<String> {
    let mut names = Vec::new();
    for _ in 0..count {
        janela.key_press(Key::Tab);
        janela.run();
        let focused = janela.query_all(egui_kittest::kittest::By::new());
        let mut focused = focused.filter(|node| node.is_focused());
        names.push(
            focused
                .next()
                .and_then(|node| node.accesskit_node().label())
                .unwrap_or_default(),
        );
    }
    names
}

#[test]
fn tab_follows_the_reading_order_in_right_aligned_groups() {
    let torrents = vec![torrent(1, "album", State::Downloading)];
    let mut janela = open(torrents, Theme::Dark, WINDOW, 1.0);
    janela.key_press(Key::ArrowDown);
    janela.run();
    let path = tab_path(&mut janela, 40);
    let assert_in_order = |names: &[&str]| {
        assert!(
            path.windows(names.len()).any(|chunk| chunk == names),
            "{names:?} out of order in {path:?}"
        );
    };
    assert_in_order(&["Filtrar por nome", "Ajustes"]);
    assert_in_order(&[
        "Para o topo da fila",
        "Subir na fila",
        "Descer na fila",
        "Verificar de novo",
        "Abrir pasta",
    ]);

    janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    janela.run();
    let dir = janela.get_by_label("Pasta padrão");
    assert!(dir.is_focused(), "settings do not open on the first field");
    let path = tab_path(&mut janela, 20);
    assert!(
        path.windows(2).any(|pair| pair == ["Cancelar", "Salvar"]),
        "{path:?}"
    );
}
