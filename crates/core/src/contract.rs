//! Tipos que cruzam as bordas entre motor, tela e linha de comando.

use std::{
    fmt,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::PathBuf,
    str::FromStr,
    time::Duration,
};

use serde::{Deserialize, Serialize};

/// Info hash do torrent. Não muda entre sessões.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Id(pub [u8; 20]);

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Id {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = || format!("\"{text}\" não é um info hash de 40 dígitos hexadecimais");
        if text.len() != 40 || !text.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(invalid());
        }
        let mut bytes = [0; 20];
        for (index, byte) in bytes.iter_mut().enumerate() {
            *byte =
                u8::from_str_radix(&text[index * 2..index * 2 + 2], 16).map_err(|_| invalid())?;
        }
        Ok(Self(bytes))
    }
}

impl From<Id> for String {
    fn from(id: Id) -> Self {
        id.to_string()
    }
}

impl TryFrom<String> for Id {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    File(PathBuf),
    Magnet(String),
    /// Magnet que já está na lista e já tem os metadados.
    Pending(Id),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub id: Id,
    pub name: String,
    pub total: u64,
    /// Subpasta do torrent. `None` quando o torrent é um arquivo solto.
    pub root: Option<String>,
    pub files: Vec<PreviewFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewFile {
    /// Posição no torrent. Pode pular números: arquivo de preenchimento não aparece.
    pub index: usize,
    /// Relativo à raiz do torrent.
    pub path: PathBuf,
    pub size: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddOptions {
    pub dir: PathBuf,
    /// Índices de `PreviewFile`. `None` baixa tudo.
    pub files: Option<Vec<usize>>,
    pub stopped: bool,
    pub at_top: bool,
    /// A pessoa confirmou que os arquivos que já estão no destino são deste torrent.
    pub use_existing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    FetchingMetadata,
    Verifying,
    Downloading,
    Seeding,
    Queued,
    Stopped,
    Completed,
    Failed,
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(match self {
            Self::FetchingMetadata => "buscando metadados",
            Self::Verifying => "verificando",
            Self::Downloading => "baixando",
            Self::Seeding => "semeando",
            Self::Queued => "na fila",
            Self::Stopped => "parado",
            Self::Completed => "concluído",
            Self::Failed => "com erro",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub id: Id,
    pub name: String,
    /// Destino final, já com a subpasta do torrent.
    pub dir: PathBuf,
    pub state: State,
    pub error: Option<String>,
    /// Magnet resolvido sem pasta nem arquivos escolhidos.
    pub awaiting_choice: bool,
    /// Só dos arquivos escolhidos.
    pub size: u64,
    pub downloaded: u64,
    /// Acumulado: não zera ao pausar nem ao reabrir.
    pub uploaded: u64,
    /// Bytes por segundo.
    pub down_rate: u64,
    /// Bytes por segundo.
    pub up_rate: u64,
    pub eta: Option<Duration>,
    pub peers: u32,
    pub position: u32,
    /// Mapa de pedaços reduzido a 48 células, de 0 a 255. Vazio enquanto o motor não tem o mapa.
    pub piece_bar: Vec<u8>,
    /// Segundos Unix.
    pub added_at: u64,
    /// Segundos Unix.
    pub completed_at: Option<u64>,
}

impl Summary {
    /// De 0 a 1.
    pub fn progress(&self) -> f32 {
        if self.size == 0 {
            return 0.0;
        }
        (self.downloaded as f64 / self.size as f64).min(1.0) as f32
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Cresce a cada publicação.
    pub serial: u64,
    pub torrents: Vec<Summary>,
    pub down_rate: u64,
    pub up_rate: u64,
    pub config: Config,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Details {
    pub files: Vec<FileDetails>,
    /// Um valor por célula do canal grande, de 0 a 255.
    pub pieces: Vec<u8>,
    pub piece_count: u32,
    pub piece_size: u32,
    pub trackers: u32,
    pub magnet: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDetails {
    pub index: usize,
    pub path: PathBuf,
    pub size: u64,
    pub downloaded: u64,
    pub selected: bool,
    /// Já estava no destino antes de adicionar. "Remover apagando" o leva se estiver escolhido e não
    /// toca nele se estiver fora da escolha.
    pub preexisting: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub default_dir: PathBuf,
    pub max_downloading: u32,
    /// Bytes por segundo.
    pub down_limit: Option<u32>,
    /// Bytes por segundo.
    pub up_limit: Option<u32>,
    pub ratio_target: Option<f32>,
    pub network: Network,
    pub theme: Theme,
    pub reduce_motion: bool,
}

impl Config {
    pub fn new(default_dir: PathBuf, network: Network) -> Self {
        Self {
            default_dir,
            max_downloading: 3,
            down_limit: None,
            up_limit: None,
            ratio_target: None,
            network,
            theme: Theme::Dark,
            reduce_motion: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    pub listen: IpAddr,
    /// Zero deixa o sistema sortear.
    pub port: u16,
    pub dht: bool,
    pub lsd: bool,
    pub upnp: bool,
}

impl Network {
    /// UPnP fica desligado porque mexe no roteador da pessoa.
    pub fn public(port: u16) -> Self {
        Self {
            listen: Ipv6Addr::UNSPECIFIED.into(),
            port,
            dht: true,
            lsd: true,
            upnp: false,
        }
    }

    /// Para teste e demonstração: nada sai desta máquina. Com a escuta em loopback, o motor também
    /// ignora os trackers e os pares de fora.
    pub fn local_only(port: u16) -> Self {
        Self {
            listen: Ipv4Addr::LOCALHOST.into(),
            port,
            dht: false,
            lsd: false,
            upnp: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    NotFound(Id),
    StateInUse,
    InvalidTorrent(String),
    PathRejected {
        name: String,
        reason: String,
    },
    /// Só segue com `AddOptions::use_existing`.
    DestinationOccupied {
        existing: Vec<PathBuf>,
    },
    /// O arquivo no disco é maior que o do torrent e seria cortado: nunca segue.
    FileLarger {
        path: PathBuf,
    },
    /// O caminho pertence a outro torrent da lista: nunca segue.
    DestinationOwned {
        path: PathBuf,
        owner: Id,
    },
    /// Caminho e motivo de cada arquivo que ficou.
    NotDeleted {
        remaining: Vec<(PathBuf, String)>,
    },
    Disk(String),
    Engine(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "o torrent {id} não está na lista"),
            Self::StateInUse => f.write_str("o Seedpace já está aberto com esta pasta de estado"),
            Self::InvalidTorrent(reason) => write!(f, "torrent inválido: {reason}"),
            Self::PathRejected { name, reason } => {
                write!(f, "torrent recusado: o nome {name:?} {reason}")
            }
            Self::DestinationOccupied { existing } => {
                f.write_str("já existem arquivos com esses nomes no destino:")?;
                existing
                    .iter()
                    .try_for_each(|path| write!(f, "\n  {}", path.display()))
            }
            Self::FileLarger { path } => write!(
                f,
                "{} já existe e é maior que o arquivo do torrent; escolha outra pasta",
                path.display()
            ),
            Self::DestinationOwned { path, owner } => write!(
                f,
                "{} já é usado pelo torrent {owner}; escolha outra pasta",
                path.display()
            ),
            Self::NotDeleted { remaining } => {
                f.write_str("estes arquivos não foram apagados:")?;
                remaining
                    .iter()
                    .try_for_each(|(path, reason)| write!(f, "\n  {}: {reason}", path.display()))
            }
            Self::Disk(reason) => write!(f, "erro de disco: {reason}"),
            Self::Engine(reason) => write!(f, "erro no motor: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "00ff4a5b6c7d8e9f000102030405060708090a0b";

    #[test]
    fn id_round_trips_through_text() {
        assert_eq!(HASH.parse::<Id>().unwrap().to_string(), HASH);
    }

    #[test]
    fn id_rejects_wrong_length_sign_and_accented_letter() {
        for bad in ["", "00ff", &HASH.replace('4', "+"), &"é".repeat(20)] {
            assert!(bad.parse::<Id>().is_err(), "{bad}");
        }
    }

    #[test]
    fn local_only_network_does_not_discover_peers_outside_the_machine() {
        let network = Network::local_only(4251);
        assert!(network.listen.is_loopback() && !network.dht && !network.lsd && !network.upnp);
    }
}
