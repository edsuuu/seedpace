//! Imagens da tela em `docs/evidencias/design`, comparadas a cada execução.
//! `UPDATE_SNAPSHOTS=1 cargo test -p seedpace-ui --test imagens` regrava depois de uma mudança.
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

const TAMANHOS: [[f32; 2]; 3] = [[960.0, 600.0], [1280.0, 800.0], [1600.0, 1000.0]];

fn fotografar(
    cena: &str,
    torrents: &[Summary],
    tamanhos: &[[f32; 2]],
    preparar: impl Fn(&mut Window),
) {
    let mut resultados = SnapshotResults::new();
    fotografar_em(&mut resultados, cena, torrents, tamanhos, preparar);
}

fn fotografar_em(
    resultados: &mut SnapshotResults,
    cena: &str,
    torrents: &[Summary],
    tamanhos: &[[f32; 2]],
    preparar: impl Fn(&mut Window),
) {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/evidencias/design");
    let opcoes = SnapshotOptions::new().output_path(dir);
    for theme in [Theme::Dark, Theme::Light] {
        for size in tamanhos {
            let mut janela = open(torrents.to_vec(), theme, *size, 2.0);
            // Sem giro nem água andando: a imagem tem de ser a mesma a cada execução.
            janela.state_mut().snapshot.config.reduce_motion = true;
            preparar(&mut janela);
            janela.run();
            // Sem o ponteiro do último clique na imagem.
            janela.event(Event::PointerGone);
            janela.run();
            let nome_do_tema = format!("{theme:?}").to_lowercase();
            let [largura, altura] = size;
            janela.snapshot_options(
                format!("list-{cena}-{nome_do_tema}-{largura}x{altura}"),
                &opcoes,
            );
            resultados.extend_harness(&mut janela);
        }
    }
}

#[test]
fn sessao_com_todos_os_estados() {
    fotografar("full", &session(), &TAMANHOS, |janela| {
        selecionar(janela, 0)
    });
}

#[test]
fn vazia() {
    fotografar("empty", &[], &TAMANHOS, |_| {});
}

#[test]
fn dez_mil_itens_com_varios_selecionados() {
    fotografar("ten-thousand", &many(10_000), &TAMANHOS[..1], |janela| {
        janela.key_press(Key::End);
        janela.key_press(Key::PageUp);
        janela.run();
        for _ in 0..3 {
            janela.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
        }
    });
}

#[test]
fn nome_longo_e_aviso() {
    let mut torrents = session();
    torrents.truncate(4);
    torrents[0].name = format!(
        "gravacoes-de-campo-{}-parte-07-de-12.tar.zst",
        "mata-atlantica-e-cerrado-".repeat(9)
    );
    torrents[1].name = "Записи птиц — весна 2024".into();
    torrents[2].name = "coleção de fotos da região sul (revisão final) žluťoučký".into();
    fotografar("long-name", &torrents, &TAMANHOS[..1], |janela| {
        janela.state_mut().notices = vec!["erro de disco: não foi possível gravar em Downloads/gravacoes-de-campo, porque a pasta está protegida contra gravação".into()];
    });
}

#[test]
fn filtro_sem_resultado() {
    fotografar("no-results", &session(), &TAMANHOS[1..2], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::F);
        janela.run();
        janela.event(Event::Text("orquestra".into()));
    });
}

#[test]
fn confirmar_remocao() {
    fotografar("remove", &session(), &TAMANHOS[1..2], |janela| {
        selecionar(janela, 0);
        janela.key_press(Key::Delete);
    });
}

#[test]
fn ajustes() {
    fotografar("settings", &session(), &TAMANHOS[1..2], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    });
}

/// Seleciona a linha e entrega o detalhe dela, como o app faz.
fn selecionar(janela: &mut Window, row: usize) {
    let torrent = janela.state().snapshot.torrents[row].clone();
    janela.state_mut().details = Some((torrent.id, details(&torrent)));
    for _ in 0..=row {
        janela.key_press(Key::ArrowDown);
    }
}

/// Os oito estados, mais "aguardando escolha" e "sem pares", no menor tamanho.
#[test]
fn detalhe_em_cada_estado() {
    let todos = session();
    let com_pares = |state: State| {
        todos
            .iter()
            .find(|torrent| torrent.state == state && !torrent.awaiting_choice && torrent.peers > 0)
            .unwrap()
            .clone()
    };
    let mut casos = vec![
        ("downloading", com_pares(State::Downloading)),
        ("seeding", com_pares(State::Seeding)),
        ("queued", com_pares(State::Queued)),
        ("verifying", com_pares(State::Verifying)),
        ("stopped", com_pares(State::Stopped)),
        ("completed", com_pares(State::Completed)),
        ("failed", com_pares(State::Failed)),
        ("searching", com_pares(State::FetchingMetadata)),
    ];
    let aguardando = todos
        .iter()
        .find(|torrent| torrent.awaiting_choice)
        .unwrap();
    casos.push(("awaiting-choice", aguardando.clone()));
    let preso = todos.iter().find(|torrent| torrent.peers == 0).unwrap();
    casos.push(("no-peers", preso.clone()));
    let mut resultados = SnapshotResults::new();
    for (name, torrent) in casos {
        fotografar_em(
            &mut resultados,
            &format!("details-{name}"),
            &[torrent],
            &TAMANHOS[..1],
            |janela| selecionar(janela, 0),
        );
    }
}

fn abrir_o_dialogo(janela: &mut Window, fonte: Source) {
    janela.state_mut().screen.open([fonte]);
    janela.run();
}

fn fonte() -> Source {
    Source::File(PathBuf::from("fotos-da-serra.torrent"))
}

#[test]
fn adicionar_com_a_previa() {
    fotografar("add", &session(), &TAMANHOS[..2], |janela| {
        abrir_o_dialogo(janela, fonte());
        janela.state_mut().preview = Some(Ok(preview()));
    });
}

#[test]
fn adicionar_com_muitos_arquivos_e_nomes_longos() {
    fotografar("add-many", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
        let mut grande = preview();
        grande.name = "gravacoes-de-campo-mata-atlantica-e-cerrado-".repeat(4);
        grande.root = Some(grande.name.clone());
        grande.files = (0..5_000)
            .map(|index| PreviewFile {
                index,
                path: PathBuf::from(format!("fita {:02}", index / 100)).join(format!(
                    "{}-{index:05}.flac",
                    "amanhecer-na-serra-".repeat(5)
                )),
                size: 3 << 20,
            })
            .collect();
        grande.total = 5_000 * (3 << 20);
        janela.state_mut().preview = Some(Ok(grande));
    });
}

#[test]
fn adicionar_com_arquivos_que_ja_existem() {
    fotografar("add-existing", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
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
fn adicionar_sem_saida() {
    fotografar("add-no-way-out", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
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
fn adicionar_buscando_a_lista() {
    fotografar("add-searching", &[], &TAMANHOS[..1], |janela| {
        let magnet = "magnet:?xt=urn:btih:9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5&dn=cartilha";
        abrir_o_dialogo(janela, Source::Magnet(magnet.into()));
    });
}

#[test]
fn torrent_recusado() {
    fotografar("add-rejected", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
        janela.state_mut().preview = Some(Err(Error::InvalidTorrent(
            "o arquivo termina no meio de um número".into(),
        )));
    });
}

#[test]
fn remover_apagando() {
    fotografar("remove-and-erase", &session(), &TAMANHOS[..1], |janela| {
        selecionar(janela, 1);
        janela.key_press(Key::Delete);
        janela.run();
        janela.get_by_label("Apagar também os arquivos").click();
        let nove = |name: &str| {
            (1..=9)
                .map(|number| {
                    PathBuf::from(format!("Downloads/fotos-da-serra/{name}-{number}.txt"))
                })
                .collect()
        };
        janela.state_mut().preexisting = Some(Preexisting {
            erased: nove("roteiro"),
            kept: nove("notas"),
        });
    });
}

#[test]
fn ajustes_no_menor_tamanho() {
    fotografar("settings", &session(), &TAMANHOS[..1], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    });
}
