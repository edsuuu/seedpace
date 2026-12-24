//! Único arquivo que fala com a librqbit.

use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    io::ErrorKind,
    net::SocketAddr,
    num::NonZeroU32,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, Api, ByteBufOwned, CreateTorrentOptions,
    DhtSessionConfig, ListenerOptions, Magnet as RawMagnet, ManagedTorrent, Session,
    SessionOptions, SessionPersistenceConfig, TorrentMetaV1Info, TorrentStatsState,
    dht::DhtPersistenceConfig, limits::LimitsConfig, spawn_utils::BlockingSpawner,
};
use librqbit_tracker_comms::ONLY_LOOPBACK;
use seedpace_core::{
    Config, Error, Id, Preview, PreviewFile,
    path::{self, Rules},
    state::Condition,
};

const BYTES_PER_HASH: usize = 20;
/// A librqbit tenta cada par uma vez só por busca. Recomeçar é o que acha quem estava fora do ar.
const FETCH_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_NAME: usize = 200;
/// A librqbit pede a cota de um bloco inteiro de 16 KiB por vez. Com um limite menor, ela derruba a conexão.
pub const MIN_LIMIT: u32 = 16 << 10;

/// Um `.torrent` lido e com todos os nomes conferidos.
pub struct Torrent {
    pub preview: Preview,
    pub metadata: Metadata,
    bytes: Vec<u8>,
}

impl Torrent {
    /// # Errors
    /// `PathRejected` se algum nome sai da pasta do torrent ou cai no mesmo arquivo de outro; `InvalidTorrent` para o resto.
    pub fn parse(bytes: Vec<u8>, rules: Rules) -> Result<Self, Error> {
        let invalid = |reason: &str| Error::InvalidTorrent(reason.to_owned());
        // O texto da biblioteca é em inglês e fala do formato, não do que a pessoa fez.
        let meta = librqbit::torrent_from_bytes(&bytes)
            .map_err(|_| invalid("o arquivo não é um .torrent, ou está cortado ou estragado"))?;
        let id = Id(meta.info_hash.0);
        let mut seen = HashSet::new();
        let trackers: Vec<_> = meta
            .iter_announce()
            .filter_map(|tracker| std::str::from_utf8(tracker.as_ref()).ok())
            .filter(|tracker| !tracker.is_empty() && seen.insert(tracker.to_owned()))
            .map(ToOwned::to_owned)
            .collect();
        let info = meta.info.data;
        let encoding = info.detect_encoding();
        let text = |name: &[u8]| encoding.decode(name).0.into_owned();

        let single = info.files.is_none();
        if single && info.name.is_none() {
            // A librqbit gravaria em `torrent-content`, longe do que a conferência do destino olha.
            return Err(invalid("o arquivo não tem nome"));
        }
        let name = info.name.as_ref().map(|name| text(name.as_ref()));
        let name = name
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| id.to_string());
        path::validate(&name, rules)?;

        let mut files = Vec::new();
        let mut total_with_padding: u64 = 0;
        if single {
            total_with_padding = info.length.unwrap_or(0);
            files.push(PreviewFile {
                index: 0,
                path: PathBuf::from(&name),
                size: total_with_padding,
            });
        }
        for (index, file) in info.files.iter().flatten().enumerate() {
            total_with_padding = total_with_padding
                .checked_add(file.length)
                .ok_or_else(|| invalid("a soma dos arquivos não cabe em 64 bits"))?;
            let padding = file
                .attr
                .as_ref()
                .is_some_and(|attr| attr.as_ref().contains(&b'p'));
            if padding {
                continue;
            }
            let components: Vec<_> = file.path.iter().map(|part| text(part.as_ref())).collect();
            files.push(PreviewFile {
                index,
                path: path::relative(&components, rules)?,
                size: file.length,
            });
        }

        let paths: Vec<_> = files.iter().map(|file| file.path.clone()).collect();
        if let Some(path) = path::duplicate(&paths) {
            return Err(Error::PathRejected {
                name: path.display().to_string(),
                reason: "cairia no mesmo arquivo de outro do torrent".to_owned(),
            });
        }

        // A librqbit divide pelo tamanho do pedaço e indexa os hashes sem conferir: zero ou mapa curto derruba a sessão.
        let hashes = info.pieces.as_ref().len();
        let consistent = info.piece_length > 0
            && hashes.is_multiple_of(BYTES_PER_HASH)
            && total_with_padding.div_ceil(u64::from(info.piece_length))
                == (hashes / BYTES_PER_HASH) as u64;
        if !consistent {
            return Err(invalid("o mapa de pedaços não bate com o tamanho"));
        }
        let piece_size = info.piece_length;
        info.validate()
            .map_err(|_| invalid("os nomes ou os tamanhos dentro dele não fazem sentido"))?;

        let metadata = Metadata {
            piece_count: (hashes / BYTES_PER_HASH) as u32,
            piece_size,
            trackers: trackers.len() as u32,
            magnet: build_magnet(id, &name, &trackers),
        };
        let preview = Preview {
            id,
            total: files.iter().map(|file| file.size).sum(),
            root: (!single).then(|| name.clone()),
            name,
            files,
        };
        Ok(Self {
            preview,
            metadata,
            bytes,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// O que o painel de detalhe mostra do torrent e não muda.
#[derive(Clone)]
pub struct Metadata {
    pub piece_count: u32,
    pub piece_size: u32,
    pub trackers: u32,
    pub magnet: String,
}

impl Metadata {
    /// De quem ainda não tem os metadados, ou perdeu a cópia do `.torrent`.
    pub fn without_metadata(id: Id, magnet: Option<String>) -> Self {
        let magnet = magnet.unwrap_or_else(|| format!("magnet:?xt=urn:btih:{id}"));
        Self {
            piece_count: 0,
            piece_size: 0,
            trackers: Magnet::parse(&magnet).map_or(0, |parsed| parsed.trackers),
            magnet,
        }
    }
}

fn build_magnet(id: Id, name: &str, trackers: &[String]) -> String {
    let mut magnet = format!("magnet:?xt=urn:btih:{id}");
    let fields = trackers.iter().map(|tracker| ("tr", tracker.as_str()));
    for (field, value) in std::iter::once(("dn", name)).chain(fields) {
        magnet.extend(["&", field, "="]);
        for byte in value.bytes() {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                magnet.push(char::from(byte));
                continue;
            }
            // Escrever em `String` não falha.
            write!(magnet, "%{byte:02X}").ok();
        }
    }
    magnet
}

/// Um magnet conferido.
pub struct Magnet {
    pub id: Id,
    /// O que o magnet diz. Só vale até os metadados chegarem.
    pub name: String,
    pub text: String,
    pub trackers: u32,
}

impl Magnet {
    /// # Errors
    /// `InvalidTorrent` se não é um magnet com info hash v1.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let text = without_file_selection(text);
        let magnet = RawMagnet::parse(&text)
            .map_err(|_| Error::InvalidTorrent("o magnet está incompleto ou errado".to_owned()))?;
        let id = magnet.as_id20().ok_or_else(|| {
            Error::InvalidTorrent("o magnet não traz info hash da versão 1".to_owned())
        })?;
        let id = Id(id.0);
        let name: String = magnet
            .name
            .unwrap_or_default()
            .chars()
            .filter(|letter| !letter.is_control())
            .take(MAX_NAME)
            .collect();
        Ok(Self {
            id,
            name: if name.is_empty() {
                id.to_string()
            } else {
                name
            },
            trackers: magnet.trackers.len() as u32,
            text,
        })
    }
}

/// Tira o `so=`: quem escolhe arquivos é a pessoa, e a librqbit monta na memória a faixa inteira
/// antes de conferir (`so=0-9999999999` esgotaria a memória).
fn without_file_selection(magnet: &str) -> String {
    // A leitura de URL ignora quebra de linha e tabulação: "s\no=" também seria `so=`.
    let magnet: String = magnet
        .trim()
        .chars()
        .filter(|letter| !letter.is_control())
        .collect();
    let Some((scheme, fields)) = magnet.split_once('?') else {
        return magnet;
    };
    let fields: Vec<_> = fields
        .split('&')
        .filter(|field| {
            let name = field.split('=').next().unwrap_or_default();
            name != "so" && !name.contains('%')
        })
        .collect();
    format!("{scheme}?{}", fields.join("&"))
}

/// Lê a pasta ou o arquivo e devolve os bytes do `.torrent`.
///
/// # Errors
/// Caminho que não dá para ler, tracker que não é `http`, `https` ou `udp`, e nome que o próprio Seedpace recusaria.
pub async fn create(
    path: &Path,
    trackers: Vec<String>,
    piece_size: Option<u32>,
) -> Result<Vec<u8>, Error> {
    let known = |tracker: &str| {
        ["http://", "https://", "udp://"]
            .iter()
            .any(|scheme| tracker.starts_with(scheme))
    };
    if let Some(bad) = trackers.iter().find(|tracker| !known(tracker)) {
        return Err(Error::InvalidTorrent(format!(
            "o tracker \"{bad}\" não começa com http://, https:// ou udp://"
        )));
    }
    // "." e "fotos/.." não têm nome de arquivo, e o nome do torrent sai dele.
    let path = std::fs::canonicalize(path)
        .map_err(|error| Error::Disk(format!("{}: {error}", path.display())))?;
    let options = CreateTorrentOptions {
        name: None,
        trackers,
        piece_length: piece_size,
    };
    let mut created = librqbit::create_torrent(&path, options, &BlockingSpawner::new(1))
        .await
        .map_err(engine_error)?;
    fix_hashes(&mut created.meta.info.data)?;
    let bytes = created.as_bytes().map_err(engine_error)?.to_vec();
    Ok(Torrent::parse(bytes, Rules::for_this_system())?.bytes)
}

/// A librqbit 9.1.0 acrescenta um hash quando o total é múltiplo exato do pedaço, e esquece o do último
/// pedaço quando o último arquivo lido está vazio.
fn fix_hashes(info: &mut TorrentMetaV1Info<ByteBufOwned>) -> Result<(), Error> {
    let total = info.length.unwrap_or_else(|| {
        let files = info.files.iter().flatten();
        files.map(|file| file.length).sum()
    });
    let expected = total.div_ceil(u64::from(info.piece_length.max(1))) as usize * BYTES_PER_HASH;
    if info.pieces.0.len() < expected {
        return Err(Error::InvalidTorrent(
            "a pasta tem arquivo vazio, e a librqbit não soube fechar o último pedaço; tire o arquivo vazio e tente de novo"
                .to_owned(),
        ));
    }
    info.pieces.0.truncate(expected);
    Ok(())
}

fn librqbit_dir(state: &Path) -> PathBuf {
    state.join("librqbit")
}

/// Onde a librqbit guarda o `.torrent` enquanto ele está na sessão dela.
pub fn torrent_copy(state: &Path, id: Id) -> PathBuf {
    librqbit_dir(state).join(format!("{id}.torrent"))
}

/// Apaga o mapa de pedaços de um torrent só. Ver `delete_piece_maps`.
pub fn delete_piece_map(state: &Path, id: Id) -> Result<(), Error> {
    let piece_map = librqbit_dir(state).join(format!("{id}.bitv"));
    match std::fs::remove_file(&piece_map) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(Error::Disk(format!("{}: {error}", piece_map.display())))
        }
        _ => Ok(()),
    }
}

/// Sem os mapas de pedaços, a librqbit confere cada arquivo por inteiro. Com eles, só uma amostra:
/// pouco depois de uma queda, porque ela espera o disco gravar o mapa, mas não os dados.
pub fn delete_piece_maps(state: &Path) -> Result<(), Error> {
    let dir = librqbit_dir(state);
    let failure = |error: std::io::Error| Error::Disk(format!("{}: {error}", dir.display()));
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(failure(error)),
    };
    for entry in entries {
        let path = entry.map_err(failure)?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "bitv")
        {
            std::fs::remove_file(&path).map_err(failure)?;
        }
    }
    Ok(())
}

/// Um torrent da lista que a librqbit gravou.
#[derive(serde::Deserialize)]
pub struct Persisted {
    #[serde(rename = "info_hash")]
    pub id: Id,
    #[serde(rename = "output_folder")]
    pub destination: PathBuf,
    #[serde(rename = "only_files")]
    pub files: Option<Vec<usize>>,
}

/// A lista da librqbit só serve para recuperar o que a nossa perdeu.
pub fn persisted_list(state: &Path) -> Vec<Persisted> {
    #[derive(serde::Deserialize)]
    struct Listing {
        torrents: HashMap<usize, Persisted>,
    }
    let Ok(bytes) = std::fs::read(librqbit_dir(state).join("session.json")) else {
        return Vec::new();
    };
    match serde_json::from_slice::<Listing>(&bytes) {
        Ok(list) => {
            let mut torrents: Vec<_> = list.torrents.into_iter().collect();
            torrents.sort_by_key(|(number, _)| *number);
            torrents.into_iter().map(|(_, torrent)| torrent).collect()
        }
        Err(error) => {
            tracing::warn!(%error, "a lista da librqbit está ilegível");
            Vec::new()
        }
    }
}

/// Tira a lista da librqbit do caminho. Se ela mesma restaurasse os torrents, recriaria a pasta que
/// sumiu, cortaria arquivo que cresceu e ficaria presa buscando o `.torrent` que faltasse.
pub fn set_list_aside(state: &Path) -> Result<(), Error> {
    let list = librqbit_dir(state).join("session.json");
    match std::fs::rename(&list, list.with_added_extension("previous")) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            Err(Error::Disk(format!("{}: {error}", list.display())))
        }
        _ => Ok(()),
    }
}

/// Nunca devolve menos que `MIN_LIMIT`: o estado gravado pode ter sido editado à mão.
fn quota(limit: Option<u32>) -> Option<NonZeroU32> {
    NonZeroU32::new(limit?.max(MIN_LIMIT))
}

/// Grava a lista de pares permitidos com a rede em 127.0.0.1 e devolve o endereço dela, que é como a
/// librqbit a recebe. Um par daqui pode apresentar outros de fora (PEX), e só essa lista os barra.
fn local_peers_only(dir: &Path) -> Result<String, Error> {
    let list = dir.join("local-only.txt");
    let failure = |reason: String| Error::Disk(format!("{}: {reason}", list.display()));
    std::fs::create_dir_all(dir).map_err(|error| failure(error.to_string()))?;
    std::fs::write(&list, "local:127.0.0.0-127.255.255.255\n")
        .map_err(|error| failure(error.to_string()))?;
    let whole = std::path::absolute(&list).map_err(|error| failure(error.to_string()))?;
    url::Url::from_file_path(whole)
        .map(String::from)
        .map_err(|()| failure("o caminho não vira endereço".to_owned()))
}

pub struct RqbitSession(Arc<Session>);

impl RqbitSession {
    pub async fn open(state: &Path, config: &Config) -> Result<Self, Error> {
        let network = config.network;
        let state = librqbit_dir(state);
        let local_only = network.listen.is_loopback();
        let allowed = local_only.then(|| local_peers_only(&state)).transpose()?;
        let dht = network.dht.then(|| DhtSessionConfig {
            persistence: Some(DhtPersistenceConfig {
                config_filename: Some(state.join("dht.json")),
                ..Default::default()
            }),
            ..Default::default()
        });
        let options = SessionOptions {
            dht,
            disable_local_service_discovery: !network.lsd,
            ipv4_only: network.listen.is_ipv4(),
            allowlist_url: allowed,
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json {
                folder: Some(state),
            }),
            listen: Some(ListenerOptions {
                listen_addr: SocketAddr::new(network.listen, network.port),
                enable_upnp_port_forwarding: network.upnp,
                ipv4_only: network.listen.is_ipv4(),
                // Em loopback, sem isto, a librqbit anuncia 4240 no lugar da porta real.
                announce_port: (network.port != 0).then_some(network.port),
                ..Default::default()
            }),
            ratelimits: LimitsConfig {
                download_bps: quota(config.down_limit),
                upload_bps: quota(config.up_limit),
            },
            client_name_and_version: Some(format!("Seedpace {}", env!("CARGO_PKG_VERSION"))),
            ..Default::default()
        };
        // Ela segura um arquivo aberto por arquivo de torrent, e o app aberto pelo Finder começa com 256.
        if let Err(error) = librqbit::try_increase_nofile_limit() {
            tracing::warn!("o limite de arquivos abertos não subiu: {error:#}");
        }
        let open = Session::new_with_opts(config.default_dir.clone(), options);
        let session = ONLY_LOOPBACK
            .scope(local_only, open)
            .await
            .map_err(engine_error)?;
        Ok(Self(session))
    }

    /// Vale na hora, sem mexer nas conexões. Trocar pelo mesmo valor soltaria mais um segundo de cota.
    pub fn set_limits(&self, down: Option<u32>, up: Option<u32>) {
        let (limits, down, up) = (&self.0.ratelimits, quota(down), quota(up));
        if limits.get_download_bps() != down {
            limits.set_download_bps(down);
        }
        if limits.get_upload_bps() != up {
            limits.set_upload_bps(up);
        }
    }

    /// `destination` já vem montado e conferido por `destination::check`: aqui a librqbit pode abrir o que existe.
    /// Entra sempre parado: confere os arquivos e espera quem manda iniciar.
    pub async fn add(
        &self,
        torrent: &Torrent,
        destination: &Path,
        files: Option<Vec<usize>>,
    ) -> Result<Handle, Error> {
        let options = AddTorrentOptions {
            paused: true,
            only_files: files,
            overwrite: true,
            output_folder: Some(destination.to_string_lossy().into_owned()),
            ..Default::default()
        };
        self.0
            .add_torrent(AddTorrent::from_bytes(torrent.bytes.clone()), Some(options))
            .await
            .map_err(engine_error)?
            .into_handle()
            .map(|torrent| Handle(torrent, Api::new(self.0.clone(), None)))
            .ok_or_else(|| Error::Engine("a librqbit não devolveu o torrent".to_owned()))
    }

    /// Busca os metadados nos pares até achar. Soltar o futuro cancela.
    pub async fn fetch_metadata(&self, magnet: &str) -> Result<Vec<u8>, Error> {
        loop {
            let options = AddTorrentOptions {
                list_only: true,
                ..Default::default()
            };
            let fetch = self
                .0
                .add_torrent(AddTorrent::from_url(magnet), Some(options));
            let Ok(response) = tokio::time::timeout(FETCH_TIMEOUT, fetch).await else {
                continue;
            };
            return match response.map_err(engine_error)? {
                AddTorrentResponse::ListOnly(list) => Ok(list.torrent_bytes.to_vec()),
                _ => Err(Error::Engine(
                    "a librqbit não devolveu os metadados".to_owned(),
                )),
            };
        }
    }

    /// Tira da librqbit sem tocar nos arquivos baixados. Apaga o `.torrent` e o mapa de pedaços dela.
    pub async fn forget(&self, handle: &Handle) {
        // Sem apagar arquivos, ela só falha se o torrent já não está lá.
        if let Err(error) = self.0.delete(handle.0.id().into(), false).await {
            tracing::warn!("a librqbit não esqueceu o torrent: {error:#}");
        }
    }

    pub async fn pause(&self, handle: &Handle) -> Result<(), Error> {
        self.0.pause(&handle.0).await.map_err(engine_error)
    }

    pub async fn start(&self, handle: &Handle) -> Result<(), Error> {
        self.0.unpause(&handle.0).await.map_err(engine_error)
    }

    pub async fn select(&self, handle: &Handle, files: &[usize]) -> Result<(), Error> {
        self.0
            .update_only_files(&handle.0, &files.iter().copied().collect())
            .await
            .map_err(engine_error)
    }

    pub async fn close(&self) {
        self.0.stop().await;
    }
}

/// Um torrent dentro da librqbit. O mapa de pedaços só sai pela `Api` dela.
#[derive(Clone)]
pub struct Handle(Arc<ManagedTorrent>, Api);

/// O que a librqbit informa sobre um torrent agora.
pub struct Reading {
    pub condition: Condition,
    pub complete: bool,
    /// Durante a conferência, quanto já foi conferido.
    pub downloaded: u64,
    /// Só do período ativo. `None` fora dele.
    pub uploaded: Option<u64>,
    pub down_rate: u64,
    pub up_rate: u64,
    pub peers: u32,
    /// Bytes de cada arquivo, pelo índice no torrent. Vazio durante a conferência e com erro.
    pub per_file: Vec<u64>,
}

impl Reading {
    /// De quem não está na librqbit.
    pub fn outside(condition: Condition) -> Self {
        Self {
            condition,
            complete: false,
            downloaded: 0,
            uploaded: None,
            down_rate: 0,
            up_rate: 0,
            peers: 0,
            per_file: Vec::new(),
        }
    }
}

impl Handle {
    pub fn read(&self) -> Reading {
        let stats = self.0.stats();
        let condition = match stats.state {
            TorrentStatsState::Initializing { .. } => Condition::Checking,
            TorrentStatsState::Live => Condition::Active,
            TorrentStatsState::Paused => Condition::Paused,
            TorrentStatsState::Error => Condition::Failed(stats.error.unwrap_or_default()),
        };
        let live = stats.live.as_ref();
        Reading {
            condition,
            complete: stats.finished,
            downloaded: stats.progress_bytes,
            uploaded: live.map(|_| stats.uploaded_bytes),
            down_rate: live.map_or(0, |live| live.download_speed.as_bytes()),
            up_rate: live.map_or(0, |live| live.upload_speed.as_bytes()),
            peers: live.map_or(0, |live| live.snapshot.peer_stats.live),
            per_file: stats.file_progress,
        }
    }

    /// Mapa de pedaços reduzido. Vazio durante a conferência e com erro, quando a librqbit não tem o mapa.
    pub fn piece_map(&self, cells: usize) -> Vec<u8> {
        let Ok((has, total)) = self.1.api_dump_haves(self.0.id().into()) else {
            return Vec::new();
        };
        reduce(total as usize, cells, |piece| has[piece])
    }
}

/// Quanto de cada célula já chegou: 255 só com tudo, 0 só sem nada. Com menos pedaços que células,
/// cada pedaço cobre várias.
fn reduce(total: usize, cells: usize, has: impl Fn(usize) -> bool) -> Vec<u8> {
    let level = |cell: usize| {
        // Régua em que cada célula mede `total` e cada pedaço mede `cells`: tudo fica inteiro.
        let (start, end) = (cell * total, (cell + 1) * total);
        let filled: usize = (start / cells..end.div_ceil(cells))
            .filter(|piece| has(*piece))
            .map(|piece| end.min((piece + 1) * cells) - start.max(piece * cells))
            .sum();
        if filled == 0 {
            return 0;
        }
        (filled * 255 / total).max(1) as u8
    };
    (0..cells).map(level).collect()
}

fn engine_error(error: impl std::fmt::Display) -> Error {
    // `{:#}` mostra a cadeia inteira de causas do anyhow.
    Error::Engine(format!("{error:#}"))
}

#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod support;

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use seedpace_core::Network;

    #[test]
    fn local_only_drops_outside_peers_from_the_tracker_or_from_another_peer() {
        support::with_network(|| async {
            let _neighbor = support::HostileTracker::start();
            let temp = support::temp_dir();
            let root = temp.path();
            let origin = support::generate_files(root, "fotos-da-serra", 1000);
            let trackers = vec![support::HostileTracker::url("vizinho")];
            let bytes = create(&origin, trackers, None).await.unwrap();
            let torrent = Torrent::parse(bytes, Rules::for_this_system()).unwrap();
            let config = Config::new(root.into(), Network::local_only(support::CLIENT_PORT));
            let session = RqbitSession::open(&root.join("com espaço e #"), &config)
                .await
                .unwrap();
            let handle = session.add(&torrent, root, None).await.unwrap();

            // Do tracker, antes de qualquer conexão: o magnet conecta sem olhar a lista de permitidos.
            let mut peers = session
                .0
                .make_peer_rx_managed_torrent(&handle.0, false)
                .unwrap();
            assert_eq!(peers.next().await.unwrap().to_string(), "127.0.0.1:9");

            // De outro par (PEX): quem barra é a lista de permitidos da sessão.
            let allowed = session.0.allowlist.as_ref().unwrap();
            assert!(allowed.has("127.0.0.1".parse().unwrap()));
            for outside in ["192.0.2.1", "128.0.0.0", "::1", "2001:db8::1"] {
                assert!(!allowed.has(outside.parse().unwrap()), "{outside}");
            }
            session.close().await;
        });
    }

    fn text(value: &str) -> String {
        format!("{}:{value}", value.len())
    }

    /// `.torrent` escrito à mão, com um hash por pedaço de 16 KiB.
    fn torrent(name: &str, files: &[(&[&str], u64, &str)]) -> Vec<u8> {
        let total: u64 = files.iter().map(|(_, size, _)| size).sum();
        let list: String = files
            .iter()
            .map(|(parts, size, extra)| {
                let parts: String = parts.iter().map(|part| text(part)).collect();
                format!("d{extra}6:lengthi{size}e4:pathl{parts}ee")
            })
            .collect();
        let pieces = "h".repeat(total.div_ceil(16384) as usize * 20);
        format!(
            "d4:infod5:filesl{list}e4:name{}12:piece lengthi16384e6:pieces{}ee",
            text(name),
            text(&pieces)
        )
        .into_bytes()
    }

    fn read(bytes: Vec<u8>) -> Result<Preview, Error> {
        Torrent::parse(bytes, Rules::unix()).map(|torrent| torrent.preview)
    }

    #[test]
    fn preview_brings_root_files_and_total() {
        let preview = read(torrent(
            "fotos-da-serra",
            &[(&["dia 1", "a.jpg"], 20_000, ""), (&["leia-me.txt"], 5, "")],
        ))
        .unwrap();
        assert_eq!(preview.root.as_deref(), Some("fotos-da-serra"));
        assert_eq!(preview.total, 20_005);
        assert_eq!(preview.files[0].path, Path::new("dia 1").join("a.jpg"));
    }

    #[test]
    fn padding_is_hidden_and_the_indices_stay_those_of_the_torrent() {
        let preview = read(torrent(
            "disco-ao-vivo-flac",
            &[
                (&["1.flac"], 16_000, ""),
                (&[".pad", "384"], 384, "4:attr1:p"),
                (&["2.flac"], 100, ""),
            ],
        ))
        .unwrap();
        let indices: Vec<_> = preview.files.iter().map(|file| file.index).collect();
        assert_eq!((indices, preview.total), (vec![0, 2], 16_100));
    }

    #[test]
    fn empty_name_becomes_the_info_hash() {
        let preview = read(torrent("", &[(&["a.txt"], 1, "")])).unwrap();
        assert_eq!(preview.root, Some(preview.id.to_string()));
    }

    #[test]
    fn dangerous_name_is_rejected_in_the_root_and_in_the_files() {
        let cases = [
            torrent("..", &[(&["a"], 1, "")]),
            torrent("/etc", &[(&["a"], 1, "")]),
            torrent("x", &[(&["..", "a"], 1, "")]),
            torrent("x", &[(&["a/../../b"], 1, "")]),
            torrent("x", &[(&["a\nb"], 1, "")]),
            torrent("x", &[(&["", "a"], 1, "")]),
        ];
        for case in cases {
            let error = read(case).unwrap_err();
            assert!(matches!(error, Error::PathRejected { .. }), "{error}");
        }
    }

    #[test]
    fn names_that_become_the_same_file_on_disk_are_rejected() {
        let cases = [
            [&["IMG.jpg"][..], &["img.jpg"][..]],
            [&["Dia 1", "a.jpg"], &["dia 1", "A.jpg"]],
            [&["caf\u{e9}.jpg"], &["cafe\u{301}.jpg"]],
        ];
        for [one, other] in cases {
            let error = read(torrent("fotos", &[(one, 1, ""), (other, 1, "")])).unwrap_err();
            assert!(matches!(error, Error::PathRejected { .. }), "{error}");
        }
    }

    #[test]
    fn malformed_torrent_is_rejected_without_crashing() {
        let zero_piece = b"d4:infod6:lengthi1e4:name1:x12:piece lengthi0e6:pieces0:ee".to_vec();
        let too_few_hashes = b"d4:infod6:lengthi99999999e4:name1:x12:piece lengthi1e6:pieces20:hhhhhhhhhhhhhhhhhhhhee".to_vec();
        let no_size = b"d4:infod4:name1:x12:piece lengthi1e6:pieces0:ee".to_vec();
        let unnamed_single =
            b"d4:infod6:lengthi1e12:piece lengthi1e6:pieces20:hhhhhhhhhhhhhhhhhhhhee".to_vec();
        let huge = torrent("x", &[(&["a"], 1, "")]);
        let huge = String::from_utf8(huge).unwrap().replace(
            "6:lengthi1e4:pathl1:ae",
            "6:lengthi18446744073709551615e4:pathl1:aeed6:lengthi1e4:pathl1:be",
        );
        for bad in [
            zero_piece,
            too_few_hashes,
            no_size,
            unnamed_single,
            huge.into_bytes(),
            b"d4:info".to_vec(),
            vec![],
        ] {
            let error = read(bad).unwrap_err();
            assert!(matches!(error, Error::InvalidTorrent(_)), "{error}");
        }
    }

    const HASH: &str = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

    #[test]
    fn magnet_brings_id_name_and_trackers() {
        let parsed = Magnet::parse(&format!(
            " magnet:?xt=urn:btih:{HASH}&dn=fotos+da%0Aserra&tr=http://127.0.0.1:4250/announce%3Fa%3D1\n"
        ))
        .unwrap();
        assert_eq!(parsed.id.to_string(), HASH);
        assert_eq!(parsed.name, "fotos daserra", "sem a quebra de linha");
        assert_eq!(parsed.trackers, 1);
    }

    #[test]
    fn built_magnet_round_trips_even_with_symbols_in_name_and_tracker() {
        let name = "É 100% & meu=nome #1";
        let tracker = "http://127.0.0.1:4250/announce?chave=a&b=c".to_owned();
        let id = HASH.parse().unwrap();
        let magnet = build_magnet(id, name, std::slice::from_ref(&tracker));
        let parsed = RawMagnet::parse(&magnet).unwrap();
        assert_eq!(parsed.trackers, [tracker]);
        assert_eq!(Magnet::parse(&magnet).unwrap().name, name);
    }

    #[test]
    fn hand_edited_limit_never_goes_below_one_block() {
        assert_eq!(quota(None), None);
        assert_eq!(quota(Some(0)), NonZeroU32::new(MIN_LIMIT));
        assert_eq!(quota(Some(1 << 20)), NonZeroU32::new(1 << 20));
    }

    #[test]
    fn reduced_map_is_full_only_with_everything_and_empty_only_with_nothing() {
        assert_eq!(reduce(2, 4, |piece| piece == 1), [0, 0, 255, 255]);
        assert_eq!(reduce(3, 2, |piece| piece == 0), [170, 0]);
        assert_eq!(reduce(3, 2, |_| true), [255, 255]);
        assert_eq!(reduce(10_000, 2, |piece| piece == 0), [1, 0]);
        assert_eq!(reduce(10_000, 2, |piece| piece != 0), [254, 255]);
        assert_eq!(reduce(0, 2, |_| true), [0, 0]);
    }

    #[test]
    fn unnamed_magnet_shows_the_info_hash() {
        let parsed = Magnet::parse(&format!("magnet:?xt=urn:btih:{HASH}")).unwrap();
        assert_eq!((parsed.name.as_str(), parsed.trackers), (HASH, 0));
    }

    #[test]
    fn huge_file_range_in_a_magnet_does_not_exhaust_memory() {
        for name in ["so", "s\no", "%73o", "s%6F"] {
            let parsed = Magnet::parse(&format!(
                "magnet:?{name}=0-18446744073709551614&xt=urn:btih:{HASH}"
            ))
            .unwrap();
            assert_eq!(parsed.text, format!("magnet:?xt=urn:btih:{HASH}"));
        }
    }

    #[test]
    fn malformed_or_v2_only_magnet_is_rejected() {
        let v2 = format!("magnet:?xt=urn:btmh:1220{}", "0f".repeat(32));
        for bad in ["", "magnet:", "magnet:?dn=x", "http://exemplo.test/a", &v2] {
            assert!(
                matches!(Magnet::parse(bad), Err(Error::InvalidTorrent(_))),
                "{bad}"
            );
        }
    }
}
