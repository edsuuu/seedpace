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

fn open_dialog(window: &mut Window, sources: Vec<Source>) {
    window.state_mut().screen.open(sources);
    window.run();
}

fn file(name: &str) -> Source {
    Source::File(PathBuf::from(name))
}

/// A prévia chegou.
fn answer_preview(window: &mut Window) {
    window.state_mut().preview = Some(Ok(preview()));
    window.run();
}

fn add_options() -> AddOptions {
    AddOptions {
        dir: PathBuf::from("Downloads"),
        ..AddOptions::default()
    }
}

fn dialog_label(window: &Window) -> Option<String> {
    window
        .query_by_role(Role::Dialog)
        .and_then(|dialog| dialog.accesskit_node().label())
}

fn shows(window: &Window, text: &str) -> bool {
    window.query_all_by_label_contains(text).next().is_some()
}

#[test]
fn add_requests_the_preview_shows_the_final_folder_and_enter_confirms() {
    let mut window = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    open_dialog(&mut window, vec![file("fotos.torrent")]);
    assert_eq!(
        requests(&mut window),
        [Request::Preview(file("fotos.torrent"))]
    );
    assert!(shows(&window, "Lendo o torrent"));

    answer_preview(&mut window);
    assert_eq!(dialog_label(&window).as_deref(), Some("Adicionar torrent"));
    let destination = Path::new("Downloads").join("fotos-da-serra");
    assert!(shows(
        &window,
        &format!("Vai para {}", destination.display())
    ));
    assert!(shows(&window, "Escolhidos: 3 de 3"));
    assert_eq!(window.unnamed_widgets(), Vec::<String>::new());

    window.key_press(Key::Enter);
    window.run();
    assert_eq!(
        requests(&mut window),
        [Request::Add(preview().id, add_options())]
    );
    assert!(shows(&window, "Adicionando"));
    window.state_mut().reply = Some(Ok(()));
    window.run();
    assert!(window.query_by_role(Role::Dialog).is_none());
}

#[test]
fn unchecking_a_dir_takes_its_files_out_of_the_total_and_the_request() {
    let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
    open_dialog(&mut window, vec![file("fotos.torrent")]);
    answer_preview(&mut window);
    requests(&mut window);
    window.get_by_label("dia 2/").click();
    window.run();
    assert!(shows(&window, "Escolhidos: 2 de 3"));
    window.get_by_label("Adicionar parado").click();
    window.get_by_label("No topo da fila").click();
    window.run();
    window.get_by_label("Adicionar").click();
    window.run();
    let expected = AddOptions {
        files: Some(vec![0, 1]),
        stopped: true,
        at_top: true,
        ..add_options()
    };
    assert_eq!(
        requests(&mut window),
        [Request::Add(preview().id, expected)]
    );
}

#[test]
fn existing_files_require_the_checkbox_before_going_on() {
    let mut window = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    open_dialog(&mut window, vec![file("fotos.torrent")]);
    answer_preview(&mut window);
    window.key_press(Key::Enter);
    window.run();
    requests(&mut window);
    window.state_mut().reply = Some(Err(Error::DestinationOccupied {
        existing: vec![PathBuf::from("Downloads/fotos-da-serra/trilha.raw")],
    }));
    window.run();
    window.state_mut().reply = None;
    window.run();
    assert!(shows(&window, "Já existe 1 arquivo"));
    assert!(shows(&window, "trilha.raw"));
    let checked = window.get_by_label("Usar os arquivos que já estão aqui");
    assert_eq!(
        checked.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    assert!(
        window
            .get_by_label("Adicionar")
            .accesskit_node()
            .is_disabled()
    );

    checked.click();
    window.run();
    window.get_by_label("Adicionar").click();
    window.run();
    let expected = AddOptions {
        use_existing: true,
        ..add_options()
    };
    assert_eq!(
        requests(&mut window),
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
        let mut window = open(vec![owner.clone()], Theme::Dark, WINDOW, 1.0);
        open_dialog(&mut window, vec![file("fotos.torrent")]);
        answer_preview(&mut window);
        window.get_by_label("Adicionar").click();
        window.run();
        window.state_mut().reply = Some(Err(rejection));
        window.run();
        assert!(shows(&window, phrase), "{phrase}");
        assert!(
            window
                .get_by_label("Adicionar")
                .accesskit_node()
                .is_disabled()
        );
        assert!(
            window
                .query_by_label("Usar os arquivos que já estão aqui")
                .is_none()
        );
        window
            .get_by_role_and_label(Role::TextInput, "Salvar em")
            .focus();
        window.run();
        window.event(Event::Text("x".into()));
        window.run();
        assert!(
            !shows(&window, phrase),
            "the rejection was about the other folder"
        );
        assert!(
            !window
                .get_by_label("Adicionar")
                .accesskit_node()
                .is_disabled()
        );
    }
}

#[test]
fn rejected_torrent_shows_the_reason() {
    let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
    open_dialog(&mut window, vec![file("ruim.torrent")]);
    window.state_mut().preview = Some(Err(Error::InvalidTorrent("não é bencode".into())));
    window.run();
    assert_eq!(dialog_label(&window).as_deref(), Some("Não deu para abrir"));
    assert!(shows(&window, "torrent inválido: não é bencode"));
    window.key_press(Key::Enter);
    window.run();
    assert!(window.query_by_role(Role::Dialog).is_none());
}

#[test]
fn several_at_once_open_one_at_a_time_and_a_repeated_one_enters_once() {
    let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
    let sources = vec![
        file("um.torrent"),
        file("dois.torrent"),
        file("um.torrent"),
        file("tres.torrent"),
    ];
    open_dialog(&mut window, sources);
    for (current, name) in ["um.torrent", "dois.torrent", "tres.torrent"]
        .iter()
        .enumerate()
    {
        assert_eq!(requests(&mut window), [Request::Preview(file(name))]);
        assert!(shows(&window, &format!("{} de 3", current + 1)));
        window.state_mut().preview = None;
        window.key_press(Key::Escape);
        window.run();
    }
    assert!(window.query_by_role(Role::Dialog).is_none());
}

#[test]
fn canceling_a_magnet_search_abandons_it_and_leaving_it_searching_does_not() {
    let magnet = Source::Magnet("magnet:?xt=urn:btih:00ff".into());
    for (button, expected) in [
        ("Cancelar busca", vec![Request::Abandon(magnet.clone())]),
        ("Deixar buscando", vec![]),
    ] {
        let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
        // Sem o giro, que pede quadro novo para sempre.
        window.state_mut().snapshot.config.reduce_motion = true;
        open_dialog(&mut window, vec![magnet.clone()]);
        requests(&mut window);
        window.get_by_label(button).click();
        window.run();
        assert_eq!(requests(&mut window), expected, "{button}");
        assert!(window.query_by_role(Role::Dialog).is_none());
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
    let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
    window
        .input_mut()
        .hovered_files
        .push(HoveredFile::default());
    window.step();
    let dropped = ["a.TORRENT", "foto.jpg"].map(|name| Arc::new(Dropped(name.into())) as _);
    window.input_mut().hovered_files.clear();
    window.input_mut().dropped_files.extend(dropped);
    window.run();
    assert_eq!(requests(&mut window), [Request::Preview(file("a.TORRENT"))]);
    window.key_press(Key::Escape);
    window.run();
    assert!(shows(&window, "“foto.jpg” não é um arquivo .torrent"));
}

#[test]
fn remove_and_erase_shows_what_stays_before_allowing_confirmation() {
    let torrents = vec![torrent(1, "um", State::Seeding)];
    let id = torrents[0].id;
    let mut window = open(torrents, Theme::Dark, MIN_WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.key_press(Key::Delete);
    window.run();
    let checkbox = window.get_by_label("Apagar também os arquivos");
    assert_eq!(
        checkbox.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::False)
    );
    checkbox.click();
    window.run();
    assert_eq!(requests(&mut window), [Request::CheckRemoval(vec![id])]);
    let confirm = window.get_by_label("Remover e apagar");
    assert!(confirm.accesskit_node().is_disabled());

    window.state_mut().preexisting = Some(Preexisting {
        erased: vec![],
        kept: vec![PathBuf::from("Downloads/um/notas.txt")],
    });
    window.run();
    assert!(shows(&window, "não foi escolhido e fica"));
    assert!(shows(&window, "notas.txt"));
    window.get_by_label("Remover e apagar").click();
    window.run();
    assert_eq!(requests(&mut window), [Request::Remove(id, true)]);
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
        let mut window = open(torrents, Theme::Dark, MIN_WINDOW, 1.0);
        window.key_press(Key::ArrowDown);
        window.key_press(Key::Delete);
        window.run();
        window.get_by_label("Apagar também os arquivos").click();
        window.run();
        window.state_mut().preexisting = Some(Preexisting {
            erased: (1..=count)
                .map(|number| PathBuf::from(format!("Downloads/album/meu-{number}.txt")))
                .collect(),
            kept: vec![],
        });
        window.run();
        assert!(shows(&window, "Os arquivos deste torrent serão apagados"));
        assert!(shows(&window, notice), "{notice}");
        assert!(shows(&window, "meu-1.txt"));
        assert!(!shows(&window, "Seedpace baixou"));
        assert!(!shows(&window, "Os baixados"));
    }
}

#[test]
fn settings_save_what_was_typed_and_show_the_rejection() {
    let mut window = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();
    assert_eq!(window.unnamed_widgets(), Vec::<String>::new());
    let mut type_into = |field: &str, text: &str| {
        window.get_by_label(field).focus();
        window.run();
        window.key_press_modifiers(Modifiers::COMMAND, Key::A);
        window.event(Event::Text(text.into()));
        window.run();
    };
    type_into("Limite de descida por segundo", "2M");
    type_into("Semear até o ratio", "1,5");
    type_into("Porta", "4253");
    type_into("Downloads ao mesmo tempo", "muitos");
    window.get_by_label("Salvar").click();
    window.run();
    assert!(shows(&window, "digite um número"));
    assert_eq!(requests(&mut window), []);

    window.get_by_label("Downloads ao mesmo tempo").focus();
    window.run();
    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.event(Event::Text("5".into()));
    window.run();
    window.get_by_label("DHT").click();
    window.get_by_label("Salvar").click();
    window.run();
    let mut expected = window.state().snapshot.config.clone();
    expected.max_downloading = 5;
    expected.down_limit = Some(2 << 20);
    expected.ratio_target = Some(1.5);
    expected.network.port = 4253;
    expected.network.dht = true;
    assert_eq!(requests(&mut window), [Request::Configure(expected)]);

    window.state_mut().reply = Some(Err(Error::Engine("não serve".into())));
    window.run();
    assert!(shows(&window, "não serve"));
    assert_eq!(dialog_label(&window).as_deref(), Some("Ajustes"));
    window.state_mut().reply = None;
    window.get_by_label("Salvar").click();
    window.run();
    window.state_mut().reply = Some(Ok(()));
    window.run();
    assert!(window.query_by_role(Role::Dialog).is_none());
}

#[test]
fn notice_opens_in_full_and_can_be_cleared() {
    let mut window = open(session(), Theme::Dark, MIN_WINDOW, 1.0);
    window.state_mut().notices = vec!["estes arquivos não foram apagados:\n  a: negado".into()];
    window.run();
    window.get_by_role(Role::Alert).click();
    window.run();
    assert_eq!(dialog_label(&window).as_deref(), Some("Avisos"));
    window.get_by_label("Limpar avisos").click();
    window.run();
    assert_eq!(requests(&mut window), [Request::ClearNotices]);
}

#[test]
fn details_follow_the_selection() {
    let torrents = vec![
        torrent(1, "um", State::Downloading),
        torrent(2, "dois", State::Stopped),
    ];
    let ids: Vec<Id> = torrents.iter().map(|torrent| torrent.id).collect();
    let mut window = open(torrents, Theme::Dark, WINDOW, 1.0);
    let take_requests = |window: &mut Window| std::mem::take(&mut window.state_mut().requests);
    take_requests(&mut window);
    window.key_press(Key::ArrowDown);
    window.run();
    assert_eq!(
        take_requests(&mut window),
        [Request::ShowDetails(Some(ids[0]))]
    );
    window.key_press(Key::ArrowDown);
    window.run();
    assert_eq!(
        take_requests(&mut window),
        [Request::ShowDetails(Some(ids[1]))]
    );
    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.run();
    assert_eq!(take_requests(&mut window), [Request::ShowDetails(None)]);
    assert!(shows(&window, "2 torrents selecionados"));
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
    let mut window = open(vec![torrent.clone()], Theme::Dark, MIN_WINDOW, 1.0);
    window.state_mut().details = Some((torrent.id, details(&torrent)));
    window.key_press(Key::ArrowDown);
    window.run();
    assert!(shows(&window, phrase), "{phrase}");
    for action in actions {
        assert!(
            window.query_by_label(action).is_some(),
            "{phrase}: missing {action}"
        );
    }
    assert!(window.query_by_role(Role::ProgressIndicator).is_some());
    assert_eq!(window.unnamed_widgets(), Vec::<String>::new(), "{phrase}");
}

#[test]
fn large_bar_counts_the_pieces_and_files_change_by_keyboard() {
    let torrent = torrent(1, "fotos-da-serra", State::Downloading);
    let id = torrent.id;
    let mut window = open(vec![torrent.clone()], Theme::Dark, WINDOW, 1.0);
    window.state_mut().details = Some((id, details(&torrent)));
    window.key_press(Key::ArrowDown);
    window.run();
    let bar = window.get_by_role(Role::ProgressIndicator);
    assert_eq!(
        bar.accesskit_node().label().as_deref(),
        Some("67 de 160 pedaços")
    );
    requests(&mut window);
    window.get_by_label("dia 2/").focus();
    window.run();
    window.key_press(Key::Space);
    window.run();
    assert_eq!(
        requests(&mut window),
        [Request::SelectFiles(id, vec![0, 1])]
    );
}

#[test]
fn choosing_folder_and_files_opens_the_dialog_of_the_pending_magnet() {
    let mut pending = torrent(1, "cartilha", State::Stopped);
    pending.awaiting_choice = true;
    pending.dir = PathBuf::new();
    let id = pending.id;
    let mut window = open(vec![pending], Theme::Dark, WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.run();
    requests(&mut window);
    window.get_by_label("Escolher pasta e arquivos").click();
    window.run();
    assert_eq!(
        requests(&mut window),
        [Request::Preview(Source::Pending(id))]
    );
}

#[test]
fn home_is_shown_and_accepted_as_a_tilde() {
    let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
    let home = Path::new("casa").join("de").join("alguem");
    window.state_mut().screen.home = Some(home.clone());
    window.state_mut().snapshot.config.default_dir = home.join("Downloads");
    open_dialog(&mut window, vec![file("fotos.torrent")]);
    answer_preview(&mut window);
    let destination = Path::new("~").join("Downloads").join("fotos-da-serra");
    assert!(shows(
        &window,
        &format!("Vai para {}", destination.display())
    ));
    requests(&mut window);
    window.key_press(Key::Enter);
    window.run();
    let expected = AddOptions {
        dir: home.join("Downloads"),
        ..AddOptions::default()
    };
    assert_eq!(
        requests(&mut window),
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
fn tab_to(window: &mut Window, role: Role) -> bool {
    for _ in 0..12 {
        let focused = window.query_all_by_role(role).any(|node| node.is_focused());
        if focused {
            return true;
        }
        window.key_press(Key::Tab);
        window.run();
    }
    false
}

/// Com o foco na lista de nove, cada tecla mostra o que promete e o foco não sai dela.
fn walk_the_nine(window: &mut Window) {
    assert!(shows(window, "meu-1.txt") && !shows(window, "meu-9.txt"));
    for (key, shown, hidden) in [
        (Key::End, "meu-9.txt", "meu-1.txt"),
        (Key::Home, "meu-1.txt", "meu-9.txt"),
        (Key::PageDown, "meu-6.txt", "meu-1.txt"),
        (Key::PageUp, "meu-1.txt", "meu-6.txt"),
    ] {
        window.key_press(key);
        window.run();
        assert!(shows(window, shown), "{key:?} did not show {shown}");
        assert!(!shows(window, hidden), "{key:?} left {hidden}");
    }
    for number in 1..=9 {
        let name = format!("meu-{number}.txt");
        let mut arrows = 0;
        while !shows(window, &name) {
            arrows += 1;
            assert!(arrows < 9, "the arrows never reach {name}");
            window.key_press(Key::ArrowDown);
            window.run();
        }
    }
    window.key_press(Key::ArrowUp);
    window.run();
    let mut areas = window.query_all_by_role(Role::ScrollView);
    assert!(
        areas.any(|node| node.is_focused()),
        "the focus left the list"
    );
}

#[test]
fn remove_and_erase_shows_every_name_by_keyboard_alone() {
    let torrents = vec![torrent(1, "album", State::Seeding)];
    let mut window = open(torrents, Theme::Dark, MIN_WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.key_press(Key::Delete);
    window.run();
    assert!(tab_to(&mut window, Role::CheckBox));
    window.key_press(Key::Space);
    window.run();
    window.state_mut().preexisting = Some(Preexisting {
        erased: nine("Downloads/album"),
        kept: vec![],
    });
    window.run();

    assert!(tab_to(&mut window, Role::ScrollView));
    let name = "arquivos que já estavam na pasta também serão apagados";
    assert!(window.get_by_label(name).is_focused());
    assert_eq!(window.unnamed_widgets(), Vec::<String>::new());
    walk_the_nine(&mut window);
}

#[test]
fn existing_files_in_the_add_dialog_scroll_by_keyboard() {
    let mut window = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
    open_dialog(&mut window, vec![file("fotos.torrent")]);
    answer_preview(&mut window);
    window.key_press(Key::Enter);
    window.run();
    window.state_mut().reply = Some(Err(Error::DestinationOccupied {
        existing: nine("Downloads/fotos-da-serra"),
    }));
    window.run();
    window.state_mut().reply = None;
    window.run();
    assert!(tab_to(&mut window, Role::ScrollView));
    walk_the_nine(&mut window);
}

#[test]
fn long_error_scrolls_by_keyboard_and_a_short_one_is_no_tab_stop() {
    for (rows, scrolls) in [(1, false), (40, true)] {
        let mut window = open(vec![], Theme::Dark, MIN_WINDOW, 1.0);
        open_dialog(&mut window, vec![file("ruim.torrent")]);
        let reason = "motivo\n".repeat(rows);
        window.state_mut().preview = Some(Err(Error::InvalidTorrent(reason)));
        window.run();
        assert_eq!(tab_to(&mut window, Role::ScrollView), scrolls);
        if !scrolls {
            continue;
        }
        let top = |window: &Window| window.get_by_label_contains("motivo").rect().top();
        let before = top(&window);
        window.key_press(Key::End);
        window.run();
        assert!(top(&window) < before, "End did not scroll the error");
    }
}

#[test]
fn long_notices_scroll_by_keyboard() {
    let mut window = open(session(), Theme::Dark, MIN_WINDOW, 1.0);
    window.state_mut().notices = (1..=60).map(|n| format!("aviso de número {n}")).collect();
    window.run();
    window.get_by_role(Role::Alert).click();
    window.run();
    assert!(tab_to(&mut window, Role::ScrollView));
    let top = |window: &Window| window.get_by_label("aviso de número 60").rect().top();
    let before = top(&window);
    window.key_press(Key::PageDown);
    window.run();
    assert!(top(&window) < before, "PageDown did not scroll the notices");
}

/// Nome de quem tem o foco depois de cada Tab.
fn tab_path(window: &mut Window, count: usize) -> Vec<String> {
    let mut names = Vec::new();
    for _ in 0..count {
        window.key_press(Key::Tab);
        window.run();
        let focused = window.query_all(egui_kittest::kittest::By::new());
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
    let mut window = open(torrents, Theme::Dark, WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.run();
    let path = tab_path(&mut window, 40);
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

    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();
    let dir = window.get_by_label("Pasta padrão");
    assert!(dir.is_focused(), "settings do not open on the first field");
    let path = tab_path(&mut window, 20);
    assert!(
        path.windows(2).any(|pair| pair == ["Cancelar", "Salvar"]),
        "{path:?}"
    );
}
