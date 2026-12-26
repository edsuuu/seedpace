//! O que a pessoa faz na lista, com mouse, teclado e leitor de tela.

mod support;

use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use seedpace_core::{Source, State, Theme};
use seedpace_ui::Request;
use support::{many, open, requests, rows, selected_names, session, torrent};

const WINDOW: [f32; 2] = [1280.0, 800.0];

fn three() -> Vec<seedpace_core::Summary> {
    vec![
        torrent(1, "um", State::Downloading),
        torrent(2, "dois", State::Seeding),
        torrent(3, "tres", State::Stopped),
    ]
}

#[test]
fn row_tells_name_state_progress_speed_and_time() {
    let mut downloading = torrent(1, "fotos-da-serra", State::Downloading);
    downloading.down_rate = 1_258_291;
    downloading.eta = Some(Duration::from_secs(97));
    let mut stuck = torrent(2, "disco", State::Downloading);
    stuck.peers = 0;
    let mut failed = torrent(3, "mapas", State::Failed);
    failed.error = Some("disco cheio".into());
    let window = open(vec![downloading, stuck, failed], Theme::Dark, WINDOW, 1.0);
    let names: Vec<String> = rows(&window).into_iter().map(|(name, _)| name).collect();
    assert_eq!(
        names,
        [
            "fotos-da-serra, baixando, 42%, 1,2 MiB/s, restam 1 min 37 s",
            "disco, baixando, sem pares, 42%, 0 B/s",
            "mapas, com erro, 42%, disco cheio",
        ]
    );
}

#[test]
fn no_control_is_unnamed_and_the_list_tells_the_total() {
    for torrents in [vec![], session(), many(10_000)] {
        let total = torrents.len();
        let window = open(torrents, Theme::Dark, [960.0, 600.0], 1.0);
        assert_eq!(window.unnamed_widgets(), Vec::<String>::new());
        if total > 0 {
            let list = window.get_by_role(Role::Grid);
            assert_eq!(list.accesskit_node().label().as_deref(), Some("Torrents"));
            assert_eq!(list.accesskit_node().data().row_count(), Some(total));
        }
    }
}

#[test]
fn arrows_home_end_and_pages_move_and_keep_the_row_in_view() {
    let mut window = open(many(10_000), Theme::Dark, WINDOW, 1.0);
    let mut go = |key, expected: &str| {
        window.key_press(key);
        window.run();
        let selected = selected_names(&window);
        assert_eq!(selected.len(), 1, "{key:?}: {selected:?}");
        assert!(selected[0].ends_with(expected), "{key:?}: {selected:?}");
        let focused_label = window
            .query_all_by_role(Role::Row)
            .find(|row| row.is_focused())
            .and_then(|row| row.accesskit_node().label());
        assert!(focused_label.is_some_and(|name| name.starts_with(&selected[0])));
    };
    go(Key::ArrowDown, "-00000");
    go(Key::ArrowDown, "-00001");
    go(Key::ArrowDown, "-00002");
    go(Key::ArrowUp, "-00001");
    go(Key::End, "-09999");
    go(Key::ArrowDown, "-09999");
    go(Key::Home, "-00000");
    go(Key::ArrowUp, "-00000");
    go(Key::PageDown, "-00012");
    go(Key::PageDown, "-00024");
    go(Key::PageUp, "-00012");
}

#[test]
fn shift_extends_command_a_selects_all_and_modified_clicks_add() {
    let mut window = open(three(), Theme::Dark, WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    window.run();
    assert_eq!(selected_names(&window), ["um", "dois"]);

    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.run();
    assert_eq!(selected_names(&window), ["um", "dois", "tres"]);

    window.get_by_label_contains("um, ").click();
    window.run();
    assert_eq!(selected_names(&window), ["um"]);
    window
        .get_by_label_contains("tres, ")
        .click_modifiers(Modifiers::COMMAND);
    window.run();
    assert_eq!(selected_names(&window), ["um", "tres"]);
    window.get_by_label_contains("um, ").click();
    window.run();
    window
        .get_by_label_contains("tres, ")
        .click_modifiers(Modifiers::SHIFT);
    window.run();
    assert_eq!(selected_names(&window), ["um", "dois", "tres"]);
}

#[test]
fn space_pauses_the_active_and_resumes_when_none_is() {
    let torrents = three();
    let [one, two, three] = [torrents[0].id, torrents[1].id, torrents[2].id];
    let mut window = open(torrents, Theme::Dark, WINDOW, 1.0);
    window.key_press(Key::Space);
    window.run();
    assert_eq!(requests(&mut window), [], "nothing selected, nothing to do");

    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.key_press(Key::Space);
    window.run();
    assert_eq!(
        requests(&mut window),
        [Request::Pause(one), Request::Pause(two)]
    );
    window.key_press(Key::End);
    window.run();
    window.key_press(Key::Space);
    window.run();
    assert_eq!(requests(&mut window), [Request::Resume(three)]);
}

#[test]
fn delete_confirms_first_and_esc_gives_up() {
    let torrents = three();
    let one = torrents[0].id;
    let mut window = open(torrents, Theme::Dark, WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.key_press(Key::Delete);
    window.run();
    let dialog = window.get_by_role(Role::Dialog).accesskit_node().label();
    assert_eq!(dialog.as_deref(), Some("Remover este torrent?"));
    window.key_press(Key::Escape);
    window.run();
    assert!(window.query_by_role(Role::Dialog).is_none());
    assert_eq!(requests(&mut window), []);

    // Enter logo depois de abrir cai em "Cancelar".
    window.key_press(Key::Delete);
    window.run();
    window.key_press(Key::Enter);
    window.run();
    assert!(window.query_by_role(Role::Dialog).is_none());
    assert_eq!(requests(&mut window), []);

    window.key_press(Key::Delete);
    window.run();
    // "Remover" vem depois de "Cancelar", na leitura e no Tab.
    window.key_press(Key::Tab);
    window.run();
    window.key_press(Key::Enter);
    window.run();
    assert_eq!(requests(&mut window), [Request::Remove(one, false)]);
}

#[test]
fn open_dialog_holds_the_list_keyboard() {
    let mut window = open(three(), Theme::Dark, WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.key_press(Key::Delete);
    window.run();
    window.key_press(Key::ArrowDown);
    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.key_press(Key::Escape);
    window.run();
    assert_eq!(selected_names(&window), ["um"]);
}

#[test]
fn filtering_by_keyboard_drops_the_hidden_and_esc_returns_to_the_list() {
    let mut window = open(three(), Theme::Dark, WINDOW, 1.0);
    window.key_press(Key::ArrowDown);
    window.key_press_modifiers(Modifiers::COMMAND, Key::F);
    window.run();
    window.event(Event::Text("DOI".into()));
    window.run();
    assert_eq!(rows(&window).len(), 1);
    assert_eq!(
        selected_names(&window),
        [""; 0],
        "the hidden one left the selection"
    );
    // Dentro do campo, apagar é do texto.
    window.key_press(Key::Backspace);
    window.run();
    assert!(window.query_by_role(Role::Dialog).is_none());

    window.event(Event::Text("xyz".into()));
    window.run();
    assert!(window.query_by_label("Nada por aqui").is_some());
    window.key_press(Key::Escape);
    window.run();
    assert_eq!(rows(&window).len(), 3);
    window.key_press(Key::ArrowDown);
    window.run();
    assert_eq!(selected_names(&window).len(), 1);
}

#[test]
fn paste_accepts_a_magnet_and_explains_when_it_is_not_one() {
    let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
    // O diálogo de um magnet gira enquanto busca, e pediria quadro novo para sempre.
    window.state_mut().snapshot.config.reduce_motion = true;
    let magnet = "magnet:?xt=urn:btih:00ff4a5b6c7d8e9f000102030405060708090a0b";
    window.event(Event::Paste(format!(" {magnet}\n")));
    window.run();
    assert_eq!(
        requests(&mut window),
        [Request::Preview(Source::Magnet(magnet.into()))]
    );
    // "Deixar buscando" fecha o diálogo sem cancelar.
    window.get_by_label("Deixar buscando").click();
    window.run();
    window.event(Event::Paste("çççççççççç".into()));
    window.run();
    assert_eq!(requests(&mut window), []);
    assert!(window.query_by_label_contains("não é um magnet").is_some());
}

#[test]
fn buttons_shortcuts_and_settings_send_requests_to_the_app() {
    let mut window = open(vec![], Theme::Dark, WINDOW, 1.0);
    window.get_by_label("Abrir .torrent").click();
    window.run();
    window.key_press_modifiers(Modifiers::COMMAND, Key::O);
    window.run();
    assert_eq!(
        requests(&mut window),
        [Request::PickTorrents, Request::PickTorrents]
    );

    window.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    window.run();
    window.get_by_label("Tema claro").click();
    window.run();
    assert_eq!(requests(&mut window), [], "nothing applies before saving");
    window.get_by_label("Salvar").click();
    window.run();
    let mut expected = window.state().snapshot.config.clone();
    expected.theme = Theme::Light;
    assert_eq!(requests(&mut window), [Request::Configure(expected)]);
}

#[test]
fn states_filter_and_the_header_sorts_and_returns_to_the_queue() {
    let mut window = open(three(), Theme::Dark, WINDOW, 1.0);
    window.get_by_label("Parados, 1").click();
    window.run();
    assert_eq!(rows(&window).len(), 1);
    window.get_by_label("Todos, 3").click();
    window.run();

    let mut sort = |expected: [&str; 3]| {
        window
            .get_by_role_and_label(Role::ColumnHeader, "Nome")
            .click();
        window.run();
        let names: Vec<String> = rows(&window)
            .into_iter()
            .map(|(name, _)| name.split(',').next().unwrap().to_owned())
            .collect();
        assert_eq!(names, expected);
    };
    sort(["dois", "tres", "um"]);
    sort(["um", "tres", "dois"]);
    sort(["um", "dois", "tres"]);
}

#[test]
fn tab_visits_everything_and_the_list_takes_a_single_stop() {
    let mut window = open(session(), Theme::Dark, WINDOW, 1.0);
    let mut stops = vec![];
    for _ in 0..40 {
        window.key_press(Key::Tab);
        window.run();
        let focused_label = window
            .root()
            .children_recursive()
            .find(|node| node.accesskit_node().is_focused())
            .map(|node| node.accesskit_node().label().unwrap_or_default());
        let Some(focused_label) = focused_label else {
            continue;
        };
        if stops.first() == Some(&focused_label) {
            break;
        }
        stops.push(focused_label);
    }
    for expected in [
        "Abrir .torrent",
        "Colar magnet",
        "Ajustes",
        "Filtrar por nome",
        "Todos, 15",
        "Com erro, 1",
        "Nome",
        "Tamanho",
    ] {
        assert!(
            stops.iter().any(|stop| stop == expected),
            "{expected} not reached by Tab: {stops:?}"
        );
    }
    let in_list = stops
        .iter()
        .filter(|stop| stop.contains(", baixando"))
        .count();
    assert_eq!(in_list, 1, "{stops:?}");
}

/// Seleciona pelo teclado e rola com a roda até a seleção sair da vista.
fn select_and_scroll_away(window: &mut support::Window, shortcut: (Modifiers, Key)) {
    window.key_press_modifiers(shortcut.0, shortcut.1);
    window.run();
    window.hover_at(egui::pos2(640.0, 400.0));
    window.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -3000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    });
    // A roda desliza por alguns quadros.
    window.run_steps(12);
    assert!(
        !rows(window)
            .iter()
            .any(|(name, _)| name.contains("-00000,")),
        "the wheel did not scroll the row out of view"
    );
}

fn focused_row(window: &support::Window) -> Option<String> {
    window
        .query_all_by_role(Role::Row)
        .find(|row| row.is_focused())
        .and_then(|row| row.accesskit_node().label())
}

fn tab_to_list(window: &mut support::Window, modifiers: Modifiers) -> String {
    for _ in 0..40 {
        window.key_press_modifiers(modifiers, Key::Tab);
        window.run();
        if let Some(row) = focused_row(window) {
            return row;
        }
    }
    panic!("Tab never reached the list");
}

#[test]
fn tab_after_scrolling_returns_to_the_row_the_keys_act_on() {
    for modifiers in [Modifiers::NONE, Modifiers::SHIFT] {
        let torrents = many(10_000);
        let first = torrents[0].id;
        let mut window = open(torrents, Theme::Dark, WINDOW, 1.0);
        select_and_scroll_away(&mut window, (Modifiers::NONE, Key::ArrowDown));

        let focused_label = tab_to_list(&mut window, modifiers);
        assert!(
            focused_label.contains("-00000,"),
            "{modifiers:?}: {focused_label}"
        );
        assert_eq!(selected_names(&window).len(), 1);
        window.key_press(Key::Space);
        window.run();
        assert_eq!(requests(&mut window), [Request::Pause(first)]);
        window.key_press(Key::ArrowDown);
        window.run();
        let focused_label = focused_row(&window).expect("the arrow keeps the focus in the list");
        assert!(focused_label.contains("-00001,"), "{focused_label}");
    }
}

#[test]
fn tab_after_scrolling_keeps_the_multiple_selection() {
    let mut window = open(many(200), Theme::Dark, WINDOW, 1.0);
    select_and_scroll_away(&mut window, (Modifiers::COMMAND, Key::A));
    tab_to_list(&mut window, Modifiers::NONE);
    assert!(window.query_by_label("200 selecionados").is_some());
}

#[test]
fn esc_in_the_filter_returns_to_the_row_even_far_from_the_start() {
    let mut window = open(many(10_000), Theme::Dark, WINDOW, 1.0);
    window.key_press_modifiers(Modifiers::COMMAND, Key::F);
    window.run();
    window.event(Event::Text("-00500".into()));
    window.run();
    window.get_by_label_contains("-00500,").click();
    window.key_press_modifiers(Modifiers::COMMAND, Key::F);
    window.run();
    window.key_press(Key::Escape);
    window.run();
    let focused_label = focused_row(&window).expect("Esc returns the focus to the list");
    assert!(focused_label.contains("-00500,"), "{focused_label}");
    assert_eq!(selected_names(&window).len(), 1);
}

#[test]
fn closing_the_dialog_after_scrolling_returns_to_the_row() {
    let mut window = open(many(10_000), Theme::Dark, WINDOW, 1.0);
    select_and_scroll_away(&mut window, (Modifiers::NONE, Key::ArrowDown));
    window.key_press(Key::Delete);
    window.run();
    window.key_press(Key::Escape);
    window.run();
    let focused_label = focused_row(&window).expect("the focus returns to the list");
    assert!(focused_label.contains("-00000,"), "{focused_label}");
}

#[test]
fn screen_reader_that_focuses_a_row_acts_on_it() {
    let torrents = many(10_000);
    let mut window = open(torrents.clone(), Theme::Dark, WINDOW, 1.0);
    select_and_scroll_away(&mut window, (Modifiers::NONE, Key::ArrowDown));
    let (first, _) = rows(&window).remove(0);
    window.get_by_label(&first).focus();
    window.run();
    assert_eq!(focused_row(&window), Some(first.clone()));
    let name = first.split(',').next().unwrap();
    assert_eq!(selected_names(&window), [name]);
    window.key_press(Key::Delete);
    window.run();
    assert!(window.query_by_role(Role::Dialog).is_some());
    window.key_press(Key::Tab);
    window.run();
    window.key_press(Key::Enter);
    window.run();
    let target = torrents
        .iter()
        .find(|torrent| torrent.name == name)
        .unwrap();
    assert_eq!(requests(&mut window), [Request::Remove(target.id, false)]);
}

#[test]
fn water_only_requests_a_new_frame_while_something_changes() {
    let mut torrents = vec![torrent(1, "um", State::Downloading)];
    torrents[0].piece_bar = vec![0; 48];
    let mut window = open(torrents, Theme::Dark, WINDOW, 1.0);
    let is_idle = |window: &support::Window| {
        window.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay
            > Duration::from_secs(1)
    };
    assert!(
        is_idle(&window),
        "with nothing new the window does not redraw"
    );

    let arrive = |window: &mut support::Window, level| {
        window.state_mut().snapshot.serial += 1;
        window.state_mut().snapshot.torrents[0].piece_bar = vec![level; 48];
        window.step();
    };
    arrive(&mut window, 128);
    assert!(!is_idle(&window), "piece arrived: the cell lights up");
    window.run();
    assert!(is_idle(&window));

    window.state_mut().snapshot.config.reduce_motion = true;
    window.run();
    arrive(&mut window, 255);
    assert!(
        is_idle(&window),
        "reduced motion: changes without a transition"
    );
}

#[test]
fn ten_thousand_rows_cost_less_than_4_ms_per_frame() {
    let mut window = open(many(10_000), Theme::Dark, [1600.0, 1000.0], 1.0);
    // Só as linhas à vista são desenhadas. Contar não depende da carga da máquina; cronometrar depende.
    let drawn = window.query_all_by_role(Role::Row).count();
    assert!((1..100).contains(&drawn), "{drawn} rows drawn");
    let measure = |window: &mut support::Window, new_snapshot: bool| {
        let start = Instant::now();
        for _ in 0..100 {
            window.state_mut().snapshot.serial += u64::from(new_snapshot);
            window.step();
        }
        start.elapsed() / 100
    };
    let idle = measure(&mut window, false);
    window.key_press_modifiers(Modifiers::COMMAND, Key::A);
    window.run();
    let all_selected = measure(&mut window, false);
    let fresh_snapshot = measure(&mut window, true);
    println!(
        "10,000 rows, per frame: {idle:?}; all selected: {all_selected:?}; new snapshot: {fresh_snapshot:?}"
    );
    // O teto que vale é o do release. Em debug, com a máquina disputada, um quadro já levou 350 ms: só pega travamento.
    let ceiling = Duration::from_millis(if cfg!(debug_assertions) { 2000 } else { 4 });
    let worst = idle.max(all_selected).max(fresh_snapshot);
    assert!(worst < ceiling, "{worst:?}");
}

#[test]
fn tiny_window_does_not_crash_the_screen() {
    for size in [[375.0, 200.0], [120.0, 60.0]] {
        open(session(), Theme::Light, size, 1.0);
        open(vec![], Theme::Light, size, 1.0);
    }
}
