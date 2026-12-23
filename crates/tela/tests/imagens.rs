//! Imagens da tela em `docs/evidencias/design`, comparadas a cada execução.
//! `UPDATE_SNAPSHOTS=1 cargo test -p correnteza-tela --test imagens` regrava depois de uma mudança.
//! Só no macOS: cada sistema desenha a letra um pouco diferente.
#![cfg(target_os = "macos")]

mod apoio;

use std::path::PathBuf;

use apoio::{Janela, abrir, detalhe, muitos, previa, sessao};
use correnteza_nucleo::{ArquivoPrevia, Erro, Estado, Fonte, Resumo, Tema};
use correnteza_tela::JaExistiam;
use egui::{Event, Key, Modifiers, accesskit::Role};
use egui_kittest::kittest::Queryable;
use egui_kittest::{SnapshotOptions, SnapshotResults};

const TAMANHOS: [[f32; 2]; 3] = [[960.0, 600.0], [1280.0, 800.0], [1600.0, 1000.0]];

fn fotografar(
    cena: &str,
    torrents: &[Resumo],
    tamanhos: &[[f32; 2]],
    preparar: impl Fn(&mut Janela),
) {
    let mut resultados = SnapshotResults::new();
    fotografar_em(&mut resultados, cena, torrents, tamanhos, preparar);
}

fn fotografar_em(
    resultados: &mut SnapshotResults,
    cena: &str,
    torrents: &[Resumo],
    tamanhos: &[[f32; 2]],
    preparar: impl Fn(&mut Janela),
) {
    let pasta = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/evidencias/design");
    let opcoes = SnapshotOptions::new().output_path(pasta);
    for tema in [Tema::Escuro, Tema::Claro] {
        for tamanho in tamanhos {
            let mut janela = abrir(torrents.to_vec(), tema, *tamanho, 2.0);
            // Sem giro nem água andando: a imagem tem de ser a mesma a cada execução.
            janela.state_mut().retrato.config.reduzir_movimento = true;
            preparar(&mut janela);
            janela.run();
            // Sem o ponteiro do último clique na imagem.
            janela.event(Event::PointerGone);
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
        selecionar(janela, 0)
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
        selecionar(janela, 0);
        janela.key_press(Key::Delete);
    });
}

#[test]
fn ajustes() {
    fotografar("ajustes", &sessao(), &TAMANHOS[1..2], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    });
}

/// Seleciona a linha e entrega o detalhe dela, como o app faz.
fn selecionar(janela: &mut Janela, linha: usize) {
    let torrent = janela.state().retrato.torrents[linha].clone();
    janela.state_mut().detalhe = Some((torrent.id, detalhe(&torrent)));
    for _ in 0..=linha {
        janela.key_press(Key::ArrowDown);
    }
}

/// Os oito estados, mais "aguardando escolha" e "sem pares", no menor tamanho.
#[test]
fn detalhe_em_cada_estado() {
    let todos = sessao();
    let com_pares = |estado: Estado| {
        todos
            .iter()
            .find(|torrent| {
                torrent.estado == estado && !torrent.aguarda_escolha && torrent.pares > 0
            })
            .unwrap()
            .clone()
    };
    let mut casos = vec![
        ("baixando", com_pares(Estado::Baixando)),
        ("semeando", com_pares(Estado::Semeando)),
        ("na-fila", com_pares(Estado::NaFila)),
        ("verificando", com_pares(Estado::Verificando)),
        ("parado", com_pares(Estado::Parado)),
        ("concluido", com_pares(Estado::Concluido)),
        ("com-erro", com_pares(Estado::ComErro)),
        ("buscando", com_pares(Estado::BuscandoMetadados)),
    ];
    let aguardando = todos
        .iter()
        .find(|torrent| torrent.aguarda_escolha)
        .unwrap();
    casos.push(("aguardando", aguardando.clone()));
    let preso = todos.iter().find(|torrent| torrent.pares == 0).unwrap();
    casos.push(("sem-pares", preso.clone()));
    let mut resultados = SnapshotResults::new();
    for (nome, torrent) in casos {
        fotografar_em(
            &mut resultados,
            &format!("detalhe-{nome}"),
            &[torrent],
            &TAMANHOS[..1],
            |janela| selecionar(janela, 0),
        );
    }
}

fn abrir_o_dialogo(janela: &mut Janela, fonte: Fonte) {
    janela.state_mut().tela.abrir([fonte]);
    janela.run();
}

fn fonte() -> Fonte {
    Fonte::Arquivo(PathBuf::from("fotos-da-serra.torrent"))
}

#[test]
fn adicionar_com_a_previa() {
    fotografar("adicionar", &sessao(), &TAMANHOS[..2], |janela| {
        abrir_o_dialogo(janela, fonte());
        janela.state_mut().previa = Some(Ok(previa()));
    });
}

#[test]
fn adicionar_com_muitos_arquivos_e_nomes_longos() {
    fotografar("adicionar-muitos", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
        let mut grande = previa();
        grande.nome = "gravacoes-de-campo-mata-atlantica-e-cerrado-".repeat(4);
        grande.raiz = Some(grande.nome.clone());
        grande.arquivos = (0..5_000)
            .map(|indice| ArquivoPrevia {
                indice,
                caminho: PathBuf::from(format!("fita {:02}", indice / 100)).join(format!(
                    "{}-{indice:05}.flac",
                    "amanhecer-na-serra-".repeat(5)
                )),
                tamanho: 3 << 20,
            })
            .collect();
        grande.total = 5_000 * (3 << 20);
        janela.state_mut().previa = Some(Ok(grande));
    });
}

#[test]
fn adicionar_com_arquivos_que_ja_existem() {
    fotografar("adicionar-existentes", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
        janela.state_mut().previa = Some(Ok(previa()));
        janela.run();
        janela
            .get_by_role_and_label(Role::Button, "Adicionar")
            .click();
        janela.run();
        janela.state_mut().resposta = Some(Err(Erro::DestinoOcupado {
            existentes: ["cachoeira.raw", "trilha.raw", "dia 2/mirante.raw"]
                .map(|nome| PathBuf::from("Downloads/fotos-da-serra").join(nome))
                .into(),
        }));
    });
}

#[test]
fn adicionar_sem_saida() {
    fotografar("adicionar-sem-saida", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
        janela.state_mut().previa = Some(Ok(previa()));
        janela.run();
        janela
            .get_by_role_and_label(Role::Button, "Adicionar")
            .click();
        janela.run();
        janela.state_mut().resposta = Some(Err(Erro::ArquivoMaior {
            caminho: PathBuf::from("Downloads/fotos-da-serra/trilha.raw"),
        }));
    });
}

#[test]
fn adicionar_buscando_a_lista() {
    fotografar("adicionar-buscando", &[], &TAMANHOS[..1], |janela| {
        let magnet = "magnet:?xt=urn:btih:9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5&dn=cartilha";
        abrir_o_dialogo(janela, Fonte::Magnet(magnet.into()));
    });
}

#[test]
fn torrent_recusado() {
    fotografar("adicionar-recusado", &[], &TAMANHOS[..1], |janela| {
        abrir_o_dialogo(janela, fonte());
        janela.state_mut().previa = Some(Err(Erro::TorrentInvalido(
            "o arquivo termina no meio de um número".into(),
        )));
    });
}

#[test]
fn remover_apagando() {
    fotografar("remover-apagando", &sessao(), &TAMANHOS[..1], |janela| {
        selecionar(janela, 1);
        janela.key_press(Key::Delete);
        janela.run();
        janela.get_by_label("Apagar também os arquivos").click();
        let nove = |nome: &str| {
            (1..=9)
                .map(|numero| {
                    PathBuf::from(format!("Downloads/fotos-da-serra/{nome}-{numero}.txt"))
                })
                .collect()
        };
        janela.state_mut().ja_existiam = Some(JaExistiam {
            saem: nove("roteiro"),
            ficam: nove("notas"),
        });
    });
}

#[test]
fn ajustes_no_menor_tamanho() {
    fotografar("ajustes", &sessao(), &TAMANHOS[..1], |janela| {
        janela.key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    });
}
