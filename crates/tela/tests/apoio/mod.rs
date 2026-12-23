//! Retratos montados à mão e a tela rodando sem janela.
#![allow(dead_code)]

use std::{path::PathBuf, time::Duration};

use correnteza_nucleo::{Config, Estado, Id, Rede, Resumo, Retrato, Tema};
use correnteza_tela::{Entrada, Pedido, Tela, canal::CELULAS};
use egui::{UiBuilder, accesskit::Role};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

pub struct Caso {
    pub tela: Tela,
    pub retrato: Retrato,
    pub avisos: Vec<String>,
    /// Tudo que a tela pediu desde a última leitura.
    pub pedidos: Vec<Pedido>,
}

pub type Janela = Harness<'static, Caso>;

pub fn torrent(numero: u16, nome: &str, estado: Estado) -> Resumo {
    let mut id = [0; 20];
    id[..2].copy_from_slice(&numero.to_be_bytes());
    Resumo {
        id: Id(id),
        nome: nome.into(),
        pasta: PathBuf::from("Downloads").join(nome),
        estado,
        erro: None,
        aguarda_escolha: false,
        tamanho: 200 << 20,
        baixado: 84 << 20,
        enviado: 0,
        descida: 0,
        subida: 0,
        resta: None,
        pares: 3,
        ordem: numero.into(),
        canal: vec![],
        adicionado_em: 0,
        concluido_em: None,
    }
}

/// O motor baixa quase em ordem: cheio no começo, falhado na frente da água, seco no fim.
fn mapa(semente: u16, progresso: f64) -> Vec<u8> {
    let mut sorteio = u32::from(semente).wrapping_mul(2_654_435_761) | 1;
    // Com a frente mais larga que o que já chegou, a água ficaria maior que a porcentagem.
    let frente = 0.25_f64.min(progresso).min(1.0 - progresso);
    (0..CELULAS)
        .map(|celula| {
            sorteio ^= sorteio << 13;
            sorteio ^= sorteio >> 17;
            sorteio ^= sorteio << 5;
            let sorte = f64::from(sorteio) / f64::from(u32::MAX);
            let lugar = (celula as f64 + 0.5) / CELULAS as f64;
            let nivel = if lugar < progresso - frente {
                1.0
            } else if lugar < progresso + frente {
                sorte
            } else {
                0.0
            };
            (nivel * 255.0) as u8
        })
        .collect()
}

fn vivo(
    numero: u16,
    nome: &str,
    estado: Estado,
    (tamanho, progresso, ratio): (u64, f64, f64),
    (descida, subida, resta): (u64, u64, u64),
) -> Resumo {
    let mut resumo = torrent(numero, nome, estado);
    resumo.tamanho = tamanho;
    resumo.baixado = (tamanho as f64 * progresso) as u64;
    resumo.enviado = (tamanho as f64 * ratio) as u64;
    (resumo.descida, resumo.subida) = (descida, subida);
    resumo.resta = (resta > 0).then(|| Duration::from_secs(resta));
    resumo.canal = match estado {
        Estado::BuscandoMetadados => vec![0; CELULAS],
        // Conferir anda do começo para o fim.
        Estado::Verificando => vec![],
        _ if progresso >= 1.0 => vec![255; CELULAS],
        _ => mapa(numero, progresso),
    };
    resumo
}

/// Uma sessão comum, com todos os estados, "sem pares" e "aguardando escolha".
pub fn sessao() -> Vec<Resumo> {
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    let mut torrents = vec![
        vivo(
            1,
            "distribuicao-exemplo-26.04-desktop-arm64.iso",
            Estado::Baixando,
            (4 * GIB + 700 * MIB, 0.62, 0.18),
            (18_874_368, 1_258_291, 98),
        ),
        vivo(
            2,
            "fotos-da-serra",
            Estado::Baixando,
            (860 * MIB, 0.31, 0.02),
            (5_662_310, 86_016, 110),
        ),
        vivo(
            3,
            "disco-ao-vivo-flac",
            Estado::Baixando,
            (412 * MIB, 0.87, 0.44),
            (1_363_148, 412_876, 41),
        ),
        vivo(
            4,
            "palestras-de-astronomia-2025",
            Estado::Baixando,
            (7 * GIB, 0.12, 0.0),
            (0, 0, 0),
        ),
        vivo(
            5,
            "mapas-topograficos-1970-1990.zip",
            Estado::NaFila,
            (2 * GIB, 0.05, 0.0),
            (0, 0, 0),
        ),
        vivo(
            6,
            "acervo-de-radio-am-digitalizado",
            Estado::NaFila,
            (11 * GIB, 0.0, 0.0),
            (0, 0, 0),
        ),
        vivo(
            7,
            "curso-de-marcenaria-aulas-01-a-24",
            Estado::Verificando,
            (3 * GIB, 0.48, 1.1),
            (0, 0, 0),
        ),
        vivo(
            8,
            "9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5",
            Estado::BuscandoMetadados,
            (0, 0.0, 0.0),
            (0, 0, 0),
        ),
        vivo(
            9,
            "colecao-de-partituras-dominio-publico",
            Estado::Semeando,
            (640 * MIB, 1.0, 2.37),
            (0, 734_003, 0),
        ),
        vivo(
            10,
            "modelos-3d-de-pecas-de-reposicao",
            Estado::Semeando,
            (1_900 * MIB, 1.0, 0.81),
            (0, 2_411_724, 0),
        ),
        vivo(
            11,
            "imagens-de-satelite-baixa-resolucao",
            Estado::Semeando,
            (5 * GIB, 1.0, 12.04),
            (0, 0, 0),
        ),
        vivo(
            12,
            "dicionario-ilustrado-de-aves.epub",
            Estado::Concluido,
            (94 * MIB, 1.0, 1.0),
            (0, 0, 0),
        ),
        vivo(
            13,
            "sons-de-chuva-na-mata-48khz",
            Estado::Parado,
            (1_200 * MIB, 0.74, 0.31),
            (0, 0, 0),
        ),
        vivo(
            14,
            "cartilha-de-horta-em-casa.pdf",
            Estado::Parado,
            (0, 0.0, 0.0),
            (0, 0, 0),
        ),
        vivo(
            15,
            "backup-do-blog-de-viagens",
            Estado::ComErro,
            (380 * MIB, 0.55, 0.09),
            (0, 0, 0),
        ),
    ];
    torrents[3].pares = 0;
    torrents[13].aguarda_escolha = true;
    torrents[13].tamanho = 18 * MIB;
    torrents[14].erro = Some("erro de disco: a pasta de destino não existe mais".into());
    torrents
}

pub fn muitos(quantos: u16) -> Vec<Resumo> {
    let modelos = sessao();
    (0..quantos)
        .map(|numero| {
            let modelo = &modelos[usize::from(numero) % modelos.len()];
            Resumo {
                id: torrent(numero, "", modelo.estado).id,
                nome: format!("{}-{numero:05}", modelo.nome),
                ordem: numero.into(),
                ..modelo.clone()
            }
        })
        .collect()
}

pub fn retrato(torrents: Vec<Resumo>, tema: Tema) -> Retrato {
    let mut config = Config::nova(PathBuf::from("Downloads"), Rede::so_local(4252));
    config.tema = tema;
    config.limite_subida = Some(4 << 20);
    Retrato {
        serie: 1,
        descida: torrents.iter().map(|torrent| torrent.descida).sum(),
        subida: torrents.iter().map(|torrent| torrent.subida).sum(),
        torrents,
        config,
    }
}

pub fn abrir(torrents: Vec<Resumo>, tema: Tema, tamanho: [f32; 2], escala: f32) -> Janela {
    let caso = Caso {
        tela: Tela::default(),
        retrato: retrato(torrents, tema),
        avisos: vec![],
        pedidos: vec![],
    };
    let mut janela = Harness::builder()
        .with_size(tamanho)
        .with_pixels_per_point(escala)
        .build_ui_state(
            |ui, caso: &mut Caso| {
                let entrada = Entrada {
                    retrato: &caso.retrato,
                    detalhe: None,
                    previa: None,
                    recusa: None,
                    avisos: &caso.avisos,
                };
                // O kittest deixa uma margem em volta; a janela de verdade não tem.
                let janela = UiBuilder::new().max_rect(ui.ctx().content_rect());
                ui.scope_builder(janela, |ui| {
                    ui.set_clip_rect(ui.max_rect());
                    caso.pedidos.extend(caso.tela.desenhar(ui, &entrada));
                });
            },
            caso,
        );
    janela.run();
    janela
}

/// Nome acessível das linhas à vista e se estão selecionadas.
pub fn linhas(janela: &Janela) -> Vec<(String, bool)> {
    janela
        .query_all_by_role(Role::Row)
        .map(|linha| {
            let no = linha.accesskit_node();
            (
                no.label().unwrap_or_default(),
                no.is_selected().unwrap_or_default(),
            )
        })
        .collect()
}

pub fn selecionadas(janela: &Janela) -> Vec<String> {
    linhas(janela)
        .into_iter()
        .filter(|(_, selecionada)| *selecionada)
        .map(|(nome, _)| nome.split(',').next().unwrap_or_default().to_owned())
        .collect()
}

pub fn pedidos(janela: &mut Janela) -> Vec<Pedido> {
    std::mem::take(&mut janela.state_mut().pedidos)
}
