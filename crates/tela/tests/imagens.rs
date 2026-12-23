//! Imagens da tela em `docs/evidencias/design`, comparadas a cada execução.
//! `UPDATE_SNAPSHOTS=1 cargo test -p correnteza-tela --test imagens` regrava depois de uma mudança.
//! Só no macOS: cada sistema desenha a letra um pouco diferente.
#![cfg(target_os = "macos")]

mod apoio;

use apoio::{Janela, abrir, muitos, sessao};
use correnteza_nucleo::{Resumo, Tema};
use egui::{Event, Key, Modifiers};
use egui_kittest::{SnapshotOptions, SnapshotResults};

const TAMANHOS: [[f32; 2]; 3] = [[960.0, 600.0], [1280.0, 800.0], [1600.0, 1000.0]];

fn fotografar(cena: &str, torrents: &[Resumo], tamanhos: &[[f32; 2]], preparar: fn(&mut Janela)) {
    let pasta = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/evidencias/design");
    let opcoes = SnapshotOptions::new().output_path(pasta);
    let mut resultados = SnapshotResults::new();
    for tema in [Tema::Escuro, Tema::Claro] {
        for tamanho in tamanhos {
            let mut janela = abrir(torrents.to_vec(), tema, *tamanho, 2.0);
            preparar(&mut janela);
            janela.run();
            let nome_do_tema = format!("{tema:?}").to_lowercase();
            let [largura, altura] = tamanho;
            janela.snapshot_options(
                format!("lista-{cena}-{nome_do_tema}-{largura}x{altura}"),
                &opcoes,
            );
            resultados.extend_harness(&mut janela);
        }
    }
}

#[test]
fn sessao_com_todos_os_estados() {
    fotografar("cheia", &sessao(), &TAMANHOS, |janela| {
        janela.key_press(Key::ArrowDown);
    });
}

#[test]
fn vazia() {
    fotografar("vazia", &[], &TAMANHOS, |_| {});
}

#[test]
fn dez_mil_itens_com_varios_selecionados() {
    fotografar("dez-mil", &muitos(10_000), &TAMANHOS[..1], |janela| {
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
    let mut torrents = sessao();
    torrents.truncate(4);
    torrents[0].nome = format!(
        "gravacoes-de-campo-{}-parte-07-de-12.tar.zst",
        "mata-atlantica-e-cerrado-".repeat(9)
    );
    torrents[1].nome = "Записи птиц — весна 2024".into();
    torrents[2].nome = "coleção de fotos da região sul (revisão final) žluťoučký".into();
    fotografar("nome-longo", &torrents, &TAMANHOS[..1], |janela| {
        janela.state_mut().avisos = vec!["erro de disco: não foi possível gravar em Downloads/gravacoes-de-campo, porque a pasta está protegida contra gravação".into()];
    });
}

#[test]
fn filtro_sem_resultado() {
    fotografar("sem-resultado", &sessao(), &TAMANHOS[1..2], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::F);
        janela.run();
        janela.event(Event::Text("orquestra".into()));
    });
}

#[test]
fn confirmar_remocao() {
    fotografar("remover", &sessao(), &TAMANHOS[1..2], |janela| {
        janela.key_press(Key::ArrowDown);
        janela.key_press(Key::Delete);
    });
}

#[test]
fn ajustes() {
    fotografar("ajustes", &sessao(), &TAMANHOS[1..2], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    });
}
