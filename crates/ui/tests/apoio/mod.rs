//! Retratos montados à mão e a tela rodando sem janela.
#![allow(dead_code)]

use std::{path::PathBuf, time::Duration};

use egui::{UiBuilder, accesskit::Role};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use seedpace_core::{
    Config, Details, Error, FileDetails, Id, Network, Preview, PreviewFile, Snapshot, State,
    Summary, Theme,
};
use seedpace_ui::{Entrada, JaExistiam, Pedido, Tela, canal::CELULAS};

pub struct Caso {
    pub tela: Tela,
    pub retrato: Snapshot,
    pub detalhe: Option<(Id, Details)>,
    pub previa: Option<Result<Preview, Error>>,
    pub resposta: Option<Result<(), Error>>,
    pub ja_existiam: Option<JaExistiam>,
    pub avisos: Vec<String>,
    /// Tudo que a tela pediu desde a última leitura.
    pub pedidos: Vec<Pedido>,
}

pub type Janela = Harness<'static, Caso>;

pub fn torrent(number: u16, name: &str, state: State) -> Summary {
    let mut id = [0; 20];
    id[..2].copy_from_slice(&number.to_be_bytes());
    Summary {
        id: Id(id),
        name: name.into(),
        dir: PathBuf::from("Downloads").join(name),
        state,
        error: None,
        awaiting_choice: false,
        size: 200 << 20,
        downloaded: 84 << 20,
        uploaded: 0,
        down_rate: 0,
        up_rate: 0,
        eta: None,
        peers: 3,
        position: number.into(),
        piece_bar: vec![],
        added_at: 0,
        completed_at: None,
    }
}

/// O motor baixa quase em ordem: cheio no começo, falhado na frente da água, seco no fim.
fn mapa(semente: u16, progress: f64) -> Vec<u8> {
    let mut sorteio = u32::from(semente).wrapping_mul(2_654_435_761) | 1;
    // Com a frente mais larga que o que já chegou, a água ficaria maior que a porcentagem.
    let frente = 0.25_f64.min(progress).min(1.0 - progress);
    (0..CELULAS)
        .map(|celula| {
            sorteio ^= sorteio << 13;
            sorteio ^= sorteio >> 17;
            sorteio ^= sorteio << 5;
            let sorte = f64::from(sorteio) / f64::from(u32::MAX);
            let lugar = (celula as f64 + 0.5) / CELULAS as f64;
            let nivel = if lugar < progress - frente {
                1.0
            } else if lugar < progress + frente {
                sorte
            } else {
                0.0
            };
            (nivel * 255.0) as u8
        })
        .collect()
}

fn vivo(
    number: u16,
    name: &str,
    state: State,
    (size, progress, ratio): (u64, f64, f64),
    (down_rate, up_rate, eta): (u64, u64, u64),
) -> Summary {
    let mut resumo = torrent(number, name, state);
    resumo.size = size;
    resumo.downloaded = (size as f64 * progress) as u64;
    resumo.uploaded = (size as f64 * ratio) as u64;
    (resumo.down_rate, resumo.up_rate) = (down_rate, up_rate);
    resumo.eta = (eta > 0).then(|| Duration::from_secs(eta));
    resumo.piece_bar = match state {
        State::FetchingMetadata => vec![0; CELULAS],
        // Conferir anda do começo para o fim.
        State::Verifying => vec![],
        _ if progress >= 1.0 => vec![255; CELULAS],
        _ => mapa(number, progress),
    };
    resumo
}

/// Uma sessão comum, com todos os estados, "sem pares" e "aguardando escolha".
pub fn sessao() -> Vec<Summary> {
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    let mut torrents = vec![
        vivo(
            1,
            "distribuicao-exemplo-26.04-desktop-arm64.iso",
            State::Downloading,
            (4 * GIB + 700 * MIB, 0.62, 0.18),
            (18_874_368, 1_258_291, 98),
        ),
        vivo(
            2,
            "fotos-da-serra",
            State::Downloading,
            (860 * MIB, 0.31, 0.02),
            (5_662_310, 86_016, 110),
        ),
        vivo(
            3,
            "disco-ao-vivo-flac",
            State::Downloading,
            (412 * MIB, 0.87, 0.44),
            (1_363_148, 412_876, 41),
        ),
        vivo(
            4,
            "palestras-de-astronomia-2025",
            State::Downloading,
            (7 * GIB, 0.12, 0.0),
            (0, 0, 0),
        ),
        vivo(
            5,
            "mapas-topograficos-1970-1990.zip",
            State::Queued,
            (2 * GIB, 0.05, 0.0),
            (0, 0, 0),
        ),
        vivo(
            6,
            "acervo-de-radio-am-digitalizado",
            State::Queued,
            (11 * GIB, 0.0, 0.0),
            (0, 0, 0),
        ),
        vivo(
            7,
            "curso-de-marcenaria-aulas-01-a-24",
            State::Verifying,
            (3 * GIB, 0.48, 1.1),
            (0, 0, 0),
        ),
        vivo(
            8,
            "9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5",
            State::FetchingMetadata,
            (0, 0.0, 0.0),
            (0, 0, 0),
        ),
        vivo(
            9,
            "colecao-de-partituras-dominio-publico",
            State::Seeding,
            (640 * MIB, 1.0, 2.37),
            (0, 734_003, 0),
        ),
        vivo(
            10,
            "modelos-3d-de-pecas-de-reposicao",
            State::Seeding,
            (1_900 * MIB, 1.0, 0.81),
            (0, 2_411_724, 0),
        ),
        vivo(
            11,
            "imagens-de-satelite-baixa-resolucao",
            State::Seeding,
            (5 * GIB, 1.0, 12.04),
            (0, 0, 0),
        ),
        vivo(
            12,
            "dicionario-ilustrado-de-aves.epub",
            State::Completed,
            (94 * MIB, 1.0, 1.0),
            (0, 0, 0),
        ),
        vivo(
            13,
            "sons-de-chuva-na-mata-48khz",
            State::Stopped,
            (1_200 * MIB, 0.74, 0.31),
            (0, 0, 0),
        ),
        vivo(
            14,
            "cartilha-de-horta-em-casa.pdf",
            State::Stopped,
            (0, 0.0, 0.0),
            (0, 0, 0),
        ),
        vivo(
            15,
            "backup-do-blog-de-viagens",
            State::Failed,
            (380 * MIB, 0.55, 0.09),
            (0, 0, 0),
        ),
    ];
    torrents[3].peers = 0;
    torrents[13].awaiting_choice = true;
    // Sem escolha ainda não há pasta.
    torrents[13].dir = PathBuf::new();
    torrents[13].size = 18 * MIB;
    torrents[14].error = Some("erro de disco: a pasta de destino não existe mais".into());
    torrents
}

pub fn muitos(quantos: u16) -> Vec<Summary> {
    let modelos = sessao();
    (0..quantos)
        .map(|number| {
            let modelo = &modelos[usize::from(number) % modelos.len()];
            Summary {
                id: torrent(number, "", modelo.state).id,
                name: format!("{}-{number:05}", modelo.name),
                position: number.into(),
                ..modelo.clone()
            }
        })
        .collect()
}

pub fn retrato(torrents: Vec<Summary>, theme: Theme) -> Snapshot {
    let mut config = Config::new(PathBuf::from("Downloads"), Network::local_only(4252));
    config.theme = theme;
    config.up_limit = Some(4 << 20);
    Snapshot {
        serial: 1,
        down_rate: torrents.iter().map(|torrent| torrent.down_rate).sum(),
        up_rate: torrents.iter().map(|torrent| torrent.up_rate).sum(),
        torrents,
        config,
    }
}

pub fn abrir(torrents: Vec<Summary>, theme: Theme, size: [f32; 2], escala: f32) -> Janela {
    let caso = Caso {
        tela: Tela::default(),
        retrato: retrato(torrents, theme),
        detalhe: None,
        previa: None,
        resposta: None,
        ja_existiam: None,
        avisos: vec![],
        pedidos: vec![],
    };
    let mut janela = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(escala)
        .build_ui_state(
            |ui, caso: &mut Caso| {
                let entrada = Entrada {
                    retrato: &caso.retrato,
                    detalhe: caso.detalhe.as_ref(),
                    previa: caso.previa.as_ref(),
                    resposta: caso.resposta.as_ref(),
                    ja_existiam: caso.ja_existiam.as_ref(),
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
        .map(|(name, _)| name.split(',').next().unwrap_or_default().to_owned())
        .collect()
}

/// O que foi pedido desde a última leitura. O pedido de detalhe segue a seleção e tem teste próprio.
pub fn pedidos(janela: &mut Janela) -> Vec<Pedido> {
    let mut pedidos = std::mem::take(&mut janela.state_mut().pedidos);
    pedidos.retain(|pedido| !matches!(pedido, Pedido::Detalhar(_)));
    pedidos
}

/// Três arquivos, um deles dentro de uma pasta.
pub fn previa() -> Preview {
    let arquivo = |index, path: &str| PreviewFile {
        index,
        path: PathBuf::from(path),
        size: 4 << 20,
    };
    Preview {
        id: Id([0xAB; 20]),
        name: "fotos-da-serra".into(),
        total: 12 << 20,
        root: Some("fotos-da-serra".into()),
        files: vec![
            arquivo(0, "cachoeira.raw"),
            arquivo(1, "trilha.raw"),
            arquivo(2, "dia 2/mirante.raw"),
        ],
    }
}

/// Os arquivos de [`previa`] e um mapa de 160 pedaços, cheio até onde o torrent chegou.
pub fn detalhe(torrent: &Summary) -> Details {
    let sem_lista = torrent.state == State::FetchingMetadata;
    let sem_mapa = sem_lista || matches!(torrent.state, State::Verifying | State::Failed);
    let completo = matches!(torrent.state, State::Seeding | State::Completed);
    let files = previa().files.into_iter().map(|arquivo| FileDetails {
        index: arquivo.index,
        path: arquivo.path,
        size: arquivo.size,
        downloaded: if completo {
            arquivo.size
        } else {
            (arquivo.size as f64 * f64::from(torrent.progress())) as u64
        },
        selected: true,
        preexisting: false,
    });
    let chegaram = (160.0 * f64::from(torrent.progress())).round() as u32;
    let pieces = (0..160)
        .map(|pedaco| if pedaco < chegaram { 255 } else { 0 })
        .collect();
    Details {
        files: if sem_lista { vec![] } else { files.collect() },
        pieces: if sem_mapa { vec![] } else { pieces },
        piece_count: if sem_lista { 0 } else { 160 },
        piece_size: 256 << 10,
        trackers: 1,
        magnet: format!("magnet:?xt=urn:btih:{}", torrent.id),
    }
}
