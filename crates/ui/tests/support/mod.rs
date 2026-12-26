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
use seedpace_ui::{FrameData, Preexisting, Request, Screen, piece_bar::CELLS};

pub struct Fixture {
    pub screen: Screen,
    pub snapshot: Snapshot,
    pub details: Option<(Id, Details)>,
    pub preview: Option<Result<Preview, Error>>,
    pub reply: Option<Result<(), Error>>,
    pub preexisting: Option<Preexisting>,
    pub notices: Vec<String>,
    /// Tudo que a tela pediu desde a última leitura.
    pub requests: Vec<Request>,
}

pub type Window = Harness<'static, Fixture>;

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
fn map(seed: u16, progress: f64) -> Vec<u8> {
    let mut random = u32::from(seed).wrapping_mul(2_654_435_761) | 1;
    // Com a frente mais larga que o que já chegou, a água ficaria maior que a porcentagem.
    let front = 0.25_f64.min(progress).min(1.0 - progress);
    (0..CELLS)
        .map(|cell| {
            random ^= random << 13;
            random ^= random >> 17;
            random ^= random << 5;
            let chance = f64::from(random) / f64::from(u32::MAX);
            let place = (cell as f64 + 0.5) / CELLS as f64;
            let level = if place < progress - front {
                1.0
            } else if place < progress + front {
                chance
            } else {
                0.0
            };
            (level * 255.0) as u8
        })
        .collect()
}

fn active(
    number: u16,
    name: &str,
    state: State,
    (size, progress, ratio): (u64, f64, f64),
    (down_rate, up_rate, eta): (u64, u64, u64),
) -> Summary {
    let mut summary = torrent(number, name, state);
    summary.size = size;
    summary.downloaded = (size as f64 * progress) as u64;
    summary.uploaded = (size as f64 * ratio) as u64;
    (summary.down_rate, summary.up_rate) = (down_rate, up_rate);
    summary.eta = (eta > 0).then(|| Duration::from_secs(eta));
    summary.piece_bar = match state {
        State::FetchingMetadata => vec![0; CELLS],
        // Conferir anda do começo para o fim.
        State::Verifying => vec![],
        _ if progress >= 1.0 => vec![255; CELLS],
        _ => map(number, progress),
    };
    summary
}

/// Uma sessão comum, com todos os estados, "sem pares" e "aguardando escolha".
pub fn session() -> Vec<Summary> {
    const MIB: u64 = 1 << 20;
    const GIB: u64 = 1 << 30;
    let mut torrents = vec![
        active(
            1,
            "distribuicao-exemplo-26.04-desktop-arm64.iso",
            State::Downloading,
            (4 * GIB + 700 * MIB, 0.62, 0.18),
            (18_874_368, 1_258_291, 98),
        ),
        active(
            2,
            "fotos-da-serra",
            State::Downloading,
            (860 * MIB, 0.31, 0.02),
            (5_662_310, 86_016, 110),
        ),
        active(
            3,
            "disco-ao-vivo-flac",
            State::Downloading,
            (412 * MIB, 0.87, 0.44),
            (1_363_148, 412_876, 41),
        ),
        active(
            4,
            "palestras-de-astronomia-2025",
            State::Downloading,
            (7 * GIB, 0.12, 0.0),
            (0, 0, 0),
        ),
        active(
            5,
            "mapas-topograficos-1970-1990.zip",
            State::Queued,
            (2 * GIB, 0.05, 0.0),
            (0, 0, 0),
        ),
        active(
            6,
            "acervo-de-radio-am-digitalizado",
            State::Queued,
            (11 * GIB, 0.0, 0.0),
            (0, 0, 0),
        ),
        active(
            7,
            "curso-de-marcenaria-aulas-01-a-24",
            State::Verifying,
            (3 * GIB, 0.48, 1.1),
            (0, 0, 0),
        ),
        active(
            8,
            "9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5",
            State::FetchingMetadata,
            (0, 0.0, 0.0),
            (0, 0, 0),
        ),
        active(
            9,
            "colecao-de-partituras-dominio-publico",
            State::Seeding,
            (640 * MIB, 1.0, 2.37),
            (0, 734_003, 0),
        ),
        active(
            10,
            "modelos-3d-de-pecas-de-reposicao",
            State::Seeding,
            (1_900 * MIB, 1.0, 0.81),
            (0, 2_411_724, 0),
        ),
        active(
            11,
            "imagens-de-satelite-baixa-resolucao",
            State::Seeding,
            (5 * GIB, 1.0, 12.04),
            (0, 0, 0),
        ),
        active(
            12,
            "dicionario-ilustrado-de-aves.epub",
            State::Completed,
            (94 * MIB, 1.0, 1.0),
            (0, 0, 0),
        ),
        active(
            13,
            "sons-de-chuva-na-mata-48khz",
            State::Stopped,
            (1_200 * MIB, 0.74, 0.31),
            (0, 0, 0),
        ),
        active(
            14,
            "cartilha-de-horta-em-casa.pdf",
            State::Stopped,
            (0, 0.0, 0.0),
            (0, 0, 0),
        ),
        active(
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

pub fn many(count: u16) -> Vec<Summary> {
    let templates = session();
    (0..count)
        .map(|number| {
            let template = &templates[usize::from(number) % templates.len()];
            Summary {
                id: torrent(number, "", template.state).id,
                name: format!("{}-{number:05}", template.name),
                position: number.into(),
                ..template.clone()
            }
        })
        .collect()
}

pub fn snapshot(torrents: Vec<Summary>, theme: Theme) -> Snapshot {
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

pub fn open(torrents: Vec<Summary>, theme: Theme, size: [f32; 2], scale: f32) -> Window {
    let fixture = Fixture {
        screen: Screen::default(),
        snapshot: snapshot(torrents, theme),
        details: None,
        preview: None,
        reply: None,
        preexisting: None,
        notices: vec![],
        requests: vec![],
    };
    let mut janela = Harness::builder()
        .with_size(size)
        .with_pixels_per_point(scale)
        .build_ui_state(
            |ui, fixture: &mut Fixture| {
                let data = FrameData {
                    snapshot: &fixture.snapshot,
                    details: fixture.details.as_ref(),
                    preview: fixture.preview.as_ref(),
                    reply: fixture.reply.as_ref(),
                    preexisting: fixture.preexisting.as_ref(),
                    notices: &fixture.notices,
                };
                // O kittest deixa uma margem em volta; a janela de verdade não tem.
                let janela = UiBuilder::new().max_rect(ui.ctx().content_rect());
                ui.scope_builder(janela, |ui| {
                    ui.set_clip_rect(ui.max_rect());
                    fixture.requests.extend(fixture.screen.draw(ui, &data));
                });
            },
            fixture,
        );
    janela.run();
    janela
}

/// Nome acessível das linhas à vista e se estão selecionadas.
pub fn rows(janela: &Window) -> Vec<(String, bool)> {
    janela
        .query_all_by_role(Role::Row)
        .map(|row| {
            let node = row.accesskit_node();
            (
                node.label().unwrap_or_default(),
                node.is_selected().unwrap_or_default(),
            )
        })
        .collect()
}

pub fn selected_names(janela: &Window) -> Vec<String> {
    rows(janela)
        .into_iter()
        .filter(|(_, selected)| *selected)
        .map(|(name, _)| name.split(',').next().unwrap_or_default().to_owned())
        .collect()
}

/// O que foi pedido desde a última leitura. O pedido de detalhe segue a seleção e tem teste próprio.
pub fn requests(janela: &mut Window) -> Vec<Request> {
    let mut requests = std::mem::take(&mut janela.state_mut().requests);
    requests.retain(|request| !matches!(request, Request::ShowDetails(_)));
    requests
}

/// Três arquivos, um deles dentro de uma pasta.
pub fn preview() -> Preview {
    let file = |index, path: &str| PreviewFile {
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
            file(0, "cachoeira.raw"),
            file(1, "trilha.raw"),
            file(2, "dia 2/mirante.raw"),
        ],
    }
}

/// Os arquivos de [`preview`] e um mapa de 160 pedaços, cheio até onde o torrent chegou.
pub fn details(torrent: &Summary) -> Details {
    let no_list = torrent.state == State::FetchingMetadata;
    let no_map = no_list || matches!(torrent.state, State::Verifying | State::Failed);
    let complete = matches!(torrent.state, State::Seeding | State::Completed);
    let files = preview().files.into_iter().map(|file| FileDetails {
        index: file.index,
        path: file.path,
        size: file.size,
        downloaded: if complete {
            file.size
        } else {
            (file.size as f64 * f64::from(torrent.progress())) as u64
        },
        selected: true,
        preexisting: false,
    });
    let arrived = (160.0 * f64::from(torrent.progress())).round() as u32;
    let pieces = (0..160)
        .map(|piece| if piece < arrived { 255 } else { 0 })
        .collect();
    Details {
        files: if no_list { vec![] } else { files.collect() },
        pieces: if no_map { vec![] } else { pieces },
        piece_count: if no_list { 0 } else { 160 },
        piece_size: 256 << 10,
        trackers: 1,
        magnet: format!("magnet:?xt=urn:btih:{}", torrent.id),
    }
}
