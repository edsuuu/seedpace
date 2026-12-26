//! Imagens da tela em `docs/evidencias/design`, comparadas a cada execução.
//! `UPDATE_SNAPSHOTS=1 cargo test -p seedpace-ui --test snapshots` regrava depois de uma mudança.
//! Só no macOS: cada sistema desenha a letra um pouco diferente.
#![cfg(target_os = "macos")]

mod support;

use std::path::PathBuf;

use egui::{Event, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::Queryable;
use egui_kittest::{SnapshotOptions, SnapshotResults};
use seedpace_core::{Error, PreviewFile, Source, State, Summary, Theme};
use seedpace_ui::Preexisting;
use support::{Window, details, many, open, preview, session};

const SIZES: [[f32; 2]; 3] = [[960.0, 600.0], [1280.0, 800.0], [1600.0, 1000.0]];

fn shoot(scene: &str, torrents: &[Summary], sizes: &[[f32; 2]], prepare: impl Fn(&mut Window)) {
    let mut results = SnapshotResults::new();
    shoot_into(&mut results, scene, torrents, sizes, prepare);
}

fn shoot_into(
    results: &mut SnapshotResults,
    scene: &str,
    torrents: &[Summary],
    sizes: &[[f32; 2]],
    prepare: impl Fn(&mut Window),
) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/evidencias/design");
    let options = SnapshotOptions::new().output_path(dir);
    for theme in [Theme::Dark, Theme::Light] {
        for size in sizes {
            let mut janela = open(torrents.to_vec(), theme, *size, 2.0);
            // Sem giro nem água andando: a imagem tem de ser a mesma a cada execução.
            janela.state_mut().snapshot.config.reduce_motion = true;
            prepare(&mut janela);
            janela.run();
            // Sem o ponteiro do último clique na imagem.
            janela.event(Event::PointerGone);
            janela.run();
            let theme_name = format!("{theme:?}").to_lowercase();
            let [width, height] = size;
            janela.snapshot_options(
                format!("list-{scene}-{theme_name}-{width}x{height}"),
                &options,
            );
            results.extend_harness(&mut janela);
        }
    }
}

#[test]
fn session_with_every_state() {
    shoot("full", &session(), &SIZES, |janela| select(janela, 0));
}

#[test]
fn empty_list() {
    shoot("empty", &[], &SIZES, |_| {});
}

#[test]
fn ten_thousand_items_with_several_selected() {
    shoot("ten-thousand", &many(10_000), &SIZES[..1], |janela| {
        janela.key_press(Key::End);
        janela.key_press(Key::PageUp);
        janela.run();
        for _ in 0..3 {
            janela.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
        }
    });
}

#[test]
fn long_name_and_notice() {
    let mut torrents = session();
    torrents.truncate(4);
    torrents[0].name = format!(
        "gravacoes-de-campo-{}-parte-07-de-12.tar.zst",
        "mata-atlantica-e-cerrado-".repeat(9)
    );
    torrents[1].name = "Записи птиц — весна 2024".into();
    torrents[2].name = "coleção de fotos da região sul (revisão final) žluťoučký".into();
    shoot("long-name", &torrents, &SIZES[..1], |janela| {
        janela.state_mut().notices = vec!["erro de disco: não foi possível gravar em Downloads/gravacoes-de-campo, porque a pasta está protegida contra gravação".into()];
    });
}

#[test]
fn filter_without_results() {
    shoot("no-results", &session(), &SIZES[1..2], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::F);
        janela.run();
        janela.event(Event::Text("orquestra".into()));
    });
}

#[test]
fn confirm_removal() {
    shoot("remove", &session(), &SIZES[1..2], |janela| {
        select(janela, 0);
        janela.key_press(Key::Delete);
    });
}

#[test]
fn settings_dialog() {
    shoot("settings", &session(), &SIZES[1..2], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    });
}

/// Seleciona a linha e entrega o detalhe dela, como o app faz.
fn select(janela: &mut Window, row: usize) {
    let torrent = janela.state().snapshot.torrents[row].clone();
    janela.state_mut().details = Some((torrent.id, details(&torrent)));
    for _ in 0..=row {
        janela.key_press(Key::ArrowDown);
    }
}

/// Os oito estados, mais "aguardando escolha" e "sem pares", no menor tamanho.
#[test]
fn details_in_each_state() {
    let all = session();
    let with_peers = |state: State| {
        all.iter()
            .find(|torrent| torrent.state == state && !torrent.awaiting_choice && torrent.peers > 0)
            .unwrap()
            .clone()
    };
    let mut cases = vec![
        ("downloading", with_peers(State::Downloading)),
        ("seeding", with_peers(State::Seeding)),
        ("queued", with_peers(State::Queued)),
        ("verifying", with_peers(State::Verifying)),
        ("stopped", with_peers(State::Stopped)),
        ("completed", with_peers(State::Completed)),
        ("failed", with_peers(State::Failed)),
        ("searching", with_peers(State::FetchingMetadata)),
    ];
    let awaiting = all.iter().find(|torrent| torrent.awaiting_choice).unwrap();
    cases.push(("awaiting-choice", awaiting.clone()));
    let stuck = all.iter().find(|torrent| torrent.peers == 0).unwrap();
    cases.push(("no-peers", stuck.clone()));
    let mut results = SnapshotResults::new();
    for (name, torrent) in cases {
        shoot_into(
            &mut results,
            &format!("details-{name}"),
            &[torrent],
            &SIZES[..1],
            |janela| select(janela, 0),
        );
    }
}

fn open_dialog(janela: &mut Window, source: Source) {
    janela.state_mut().screen.open([source]);
    janela.run();
}

fn source() -> Source {
    Source::File(PathBuf::from("fotos-da-serra.torrent"))
}

#[test]
fn add_with_the_preview() {
    shoot("add", &session(), &SIZES[..2], |janela| {
        open_dialog(janela, source());
        janela.state_mut().preview = Some(Ok(preview()));
    });
}

#[test]
fn add_with_many_files_and_long_names() {
    shoot("add-many", &[], &SIZES[..1], |janela| {
        open_dialog(janela, source());
        let mut large = preview();
        large.name = "gravacoes-de-campo-mata-atlantica-e-cerrado-".repeat(4);
        large.root = Some(large.name.clone());
        large.files = (0..5_000)
            .map(|index| PreviewFile {
                index,
                path: PathBuf::from(format!("fita {:02}", index / 100)).join(format!(
                    "{}-{index:05}.flac",
                    "amanhecer-na-serra-".repeat(5)
                )),
                size: 3 << 20,
            })
            .collect();
        large.total = 5_000 * (3 << 20);
        janela.state_mut().preview = Some(Ok(large));
    });
}

#[test]
fn add_with_files_that_already_exist() {
    shoot("add-existing", &[], &SIZES[..1], |janela| {
        open_dialog(janela, source());
        janela.state_mut().preview = Some(Ok(preview()));
        janela.run();
        janela
            .get_by_role_and_label(Role::Button, "Adicionar")
            .click();
        janela.run();
        janela.state_mut().reply = Some(Err(Error::DestinationOccupied {
            existing: ["cachoeira.raw", "trilha.raw", "dia 2/mirante.raw"]
                .map(|name| PathBuf::from("Downloads/fotos-da-serra").join(name))
                .into(),
        }));
    });
}

#[test]
fn add_with_no_way_out() {
    shoot("add-no-way-out", &[], &SIZES[..1], |janela| {
        open_dialog(janela, source());
        janela.state_mut().preview = Some(Ok(preview()));
        janela.run();
        janela
            .get_by_role_and_label(Role::Button, "Adicionar")
            .click();
        janela.run();
        janela.state_mut().reply = Some(Err(Error::FileLarger {
            path: PathBuf::from("Downloads/fotos-da-serra/trilha.raw"),
        }));
    });
}

#[test]
fn add_while_searching_for_the_list() {
    shoot("add-searching", &[], &SIZES[..1], |janela| {
        let magnet = "magnet:?xt=urn:btih:9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5&dn=cartilha";
        open_dialog(janela, Source::Magnet(magnet.into()));
    });
}

#[test]
fn rejected_torrent() {
    shoot("add-rejected", &[], &SIZES[..1], |janela| {
        open_dialog(janela, source());
        janela.state_mut().preview = Some(Err(Error::InvalidTorrent(
            "o arquivo termina no meio de um número".into(),
        )));
    });
}

#[test]
fn remove_and_erase() {
    shoot("remove-and-erase", &session(), &SIZES[..1], |janela| {
        select(janela, 1);
        janela.key_press(Key::Delete);
        janela.run();
        janela.get_by_label("Apagar também os arquivos").click();
        let nine = |name: &str| {
            (1..=9)
                .map(|number| {
                    PathBuf::from(format!("Downloads/fotos-da-serra/{name}-{number}.txt"))
                })
                .collect()
        };
        janela.state_mut().preexisting = Some(Preexisting {
            erased: nine("roteiro"),
            kept: nine("notas"),
        });
    });
}

#[test]
fn settings_at_the_smallest_size() {
    shoot("settings", &session(), &SIZES[..1], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    });
}
