//! O que o Seedpace guarda em disco: a lista, a cópia de cada `.torrent` e a trava de instância.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use seedpace_core::{AddOptions, Config, Error, Id, Snapshot, path::Regras, state::Intencao};
use serde::{Deserialize, Serialize};

use crate::rqbit::{self, Torrent};

const MAX_TORRENT: u64 = 32 << 20;
const RETRATO: &str = "retrato.json";

/// O último retrato gravado em `dir`, sem abrir o motor nem pegar a trava. `None` se nunca houve um.
///
/// # Errors
/// `Disk` se o arquivo existe e não pode ser lido.
pub fn ultimo_retrato(dir: &Path) -> Result<Option<Snapshot>, Error> {
    let path = dir.join(RETRATO);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(falha(&path, error)),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| Error::Disk(format!("{}: {error}", path.display())))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedState {
    /// Ligada enquanto o motor roda. Encontrada ligada ao abrir, a sessão anterior não fechou direito.
    pub sessao_aberta: bool,
    pub config: Config,
    /// Na ordem da fila.
    pub torrents: Vec<Registro>,
}

/// O que não se perde de um torrent quando o app fecha ou cai.
#[derive(Clone, Serialize, Deserialize)]
pub struct Registro {
    pub id: Id,
    pub name: String,
    pub magnet: Option<String>,
    /// Pedido que veio junto do magnet e vale quando os metadados chegarem.
    pub adicao: Option<AddOptions>,
    /// Pasta escolhida, sem a subpasta do torrent. `None` até um destino ser aceito.
    pub dir: Option<PathBuf>,
    /// Índices de `PreviewFile`. `None` são todos.
    pub files: Option<Vec<usize>>,
    /// Índices dos arquivos que já estavam no destino antes de adicionar.
    pub ja_existiam: Vec<usize>,
    /// A librqbit já criou a pasta do torrent. Se ela sumir, é erro, e não motivo para baixar tudo de novo.
    pub colocado: bool,
    pub intencao: Intencao,
    pub uploaded: u64,
    pub added_at: u64,
    pub completed_at: Option<u64>,
}

pub struct Guarda {
    dir: PathBuf,
    /// O sistema solta a trava quando o arquivo fecha, inclusive se o processo morrer.
    trava: File,
    ultimo: Vec<u8>,
}

impl Guarda {
    /// Pega a trava e lê o estado. O estado volta `None` no primeiro uso ou se nada pôde ser lido.
    /// Vindo do `.bak`, volta com `sessao_aberta`: não dá para confiar no que veio depois dele.
    ///
    /// # Errors
    /// `StateInUse` se outro processo tem a trava; `Disk` se a pasta não serve.
    pub fn abrir(dir: &Path) -> Result<(Self, Option<SavedState>), Error> {
        criar_pasta(dir)?;
        criar_pasta(&dir.join("torrents"))?;
        let trava = dir.join("trava");
        let arquivo = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&trava)
            .map_err(|error| falha(&trava, error))?;
        match arquivo.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Error::StateInUse),
            Err(TryLockError::Error(error)) => return Err(falha(&trava, error)),
        }
        let guarda = Self {
            dir: dir.to_owned(),
            trava: arquivo,
            ultimo: Vec::new(),
        };
        let mut state = ler_ou_separar(&guarda.principal())?;
        if state.is_none() {
            state = ler_ou_separar(&guarda.reserva())?;
            if let Some(state) = &mut state {
                state.sessao_aberta = true;
            }
        }
        Ok((guarda, state))
    }

    pub fn soltar(&self) {
        // Se falhar, o sistema solta quando o arquivo fechar.
        self.trava.unlock().ok();
    }

    /// Só volta depois que o disco confirmou. Se nada mudou desde a última vez, não grava.
    pub fn gravar(&mut self, state: &SavedState) -> Result<(), Error> {
        let bytes = serde_json::to_vec_pretty(state)
            .map_err(|error| Error::Disk(format!("o estado não pôde ser gravado: {error}")))?;
        if bytes == self.ultimo {
            return Ok(());
        }
        let principal = self.principal();
        let novo = escrever_ao_lado(&principal, &bytes)?;
        // Uma queda entre as duas trocas deixa só o `.bak`, que é o estado anterior inteiro.
        match std::fs::rename(&principal, self.reserva()) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(falha(&principal, error));
            }
            _ => {}
        }
        std::fs::rename(&novo, &principal).map_err(|error| falha(&principal, error))?;
        sincronizar_pasta(&self.dir)?;
        self.ultimo = bytes;
        Ok(())
    }

    /// Cópia para `seedpace lista`. Não espera o disco: se estragar, o motor grava outra.
    pub fn gravar_retrato(&self, retrato: &Snapshot) {
        let path = self.dir.join(RETRATO);
        let novo = path.with_added_extension("tmp");
        let gravado = serde_json::to_vec(retrato)
            .map_err(std::io::Error::from)
            .and_then(|bytes| std::fs::write(&novo, bytes))
            .and_then(|()| std::fs::rename(&novo, &path));
        if let Err(error) = gravado {
            tracing::warn!(%error, "o retrato não foi gravado");
        }
    }

    pub fn guardar_torrent(&self, torrent: &Torrent) -> Result<(), Error> {
        let path = self.caminho_do_torrent(torrent.previa.id);
        let novo = escrever_ao_lado(&path, torrent.bytes())?;
        std::fs::rename(&novo, &path).map_err(|error| falha(&path, error))?;
        sincronizar_pasta(&self.dir.join("torrents"))
    }

    /// Lê a nossa cópia. Se ela sumiu ou estragou, refaz a partir da que a librqbit guarda.
    pub fn torrent(&self, id: Id) -> Result<Torrent, Error> {
        let ler = |path: &Path| {
            Torrent::ler(ler_com_teto(path)?, Regras::deste_sistema()).and_then(|torrent| {
                if torrent.previa.id == id {
                    return Ok(torrent);
                }
                Err(Error::InvalidTorrent("é de outro torrent".to_owned()))
            })
        };
        if let Ok(torrent) = ler(&self.caminho_do_torrent(id)) {
            return Ok(torrent);
        }
        let torrent = ler(&rqbit::copia_do_torrent(&self.dir, id)).map_err(|_| {
            Error::Disk(
                "a cópia do .torrent sumiu ou estragou; adicione o .torrent de novo na mesma pasta"
                    .to_owned(),
            )
        })?;
        self.guardar_torrent(&torrent)?;
        Ok(torrent)
    }

    /// Apaga a nossa cópia e a da librqbit, que só apaga a dela se o torrent está na sessão.
    /// Uma cópia que sobra não atrapalha: só a lista diz quais torrents existem.
    pub fn apagar_torrent(&self, id: Id) {
        for path in [
            self.caminho_do_torrent(id),
            rqbit::copia_do_torrent(&self.dir, id),
        ] {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != ErrorKind::NotFound
            {
                tracing::warn!(%id, %error, "a cópia do .torrent não foi apagada");
            }
        }
    }

    /// Obriga a librqbit a conferir cada pedaço na próxima vez que receber o torrent.
    pub fn apagar_mapa(&self, id: Id) -> Result<(), Error> {
        rqbit::apagar_mapa(&self.dir, id)
    }

    fn principal(&self) -> PathBuf {
        self.dir.join("correnteza.json")
    }

    fn reserva(&self) -> PathBuf {
        self.dir.join("correnteza.json.bak")
    }

    fn caminho_do_torrent(&self, id: Id) -> PathBuf {
        self.dir.join("torrents").join(format!("{id}.torrent"))
    }
}

/// Estado ilegível não é apagado nem sobrescrito: fica ao lado, como `.corrompido`.
fn ler_ou_separar(path: &Path) -> Result<Option<SavedState>, Error> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(falha(path, error)),
    };
    let error = match serde_json::from_slice(&bytes) {
        Ok(state) => return Ok(Some(state)),
        Err(error) => error,
    };
    let separado = path.with_added_extension("corrompido");
    tracing::error!(%error, arquivo = %separado.display(), "estado ilegível guardado à parte");
    std::fs::rename(path, &separado).map_err(|error| falha(path, error))?;
    Ok(None)
}

/// Grava em `<caminho>.tmp` e espera o disco. Quem chama troca pelo definitivo.
fn escrever_ao_lado(path: &Path, bytes: &[u8]) -> Result<PathBuf, Error> {
    let temporario = path.with_added_extension("tmp");
    File::create(&temporario)
        .and_then(|mut arquivo| {
            arquivo.write_all(bytes)?;
            arquivo.sync_all()
        })
        .map_err(|error| falha(&temporario, error))?;
    Ok(temporario)
}

/// Sem isto, a troca de nome pode não sobreviver a uma queda de energia.
#[cfg(unix)]
fn sincronizar_pasta(dir: &Path) -> Result<(), Error> {
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(|error| falha(dir, error))
}

/// O Windows não abre pasta como arquivo.
#[cfg(not(unix))]
fn sincronizar_pasta(_pasta: &Path) -> Result<(), Error> {
    Ok(())
}

/// Só a pessoa lê: URL de tracker pode trazer chave pessoal.
fn criar_pasta(dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(|error| falha(dir, error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| falha(dir, error))?;
    }
    Ok(())
}

pub fn ler_com_teto(path: &Path) -> Result<Vec<u8>, Error> {
    let grande = || Error::InvalidTorrent(format!("{} passa de 32 MiB", path.display()));
    let dados = std::fs::metadata(path).map_err(|error| falha(path, error))?;
    if !dados.is_file() {
        return Err(Error::Disk(format!("{} não é um arquivo", path.display())));
    }
    if dados.len() > MAX_TORRENT {
        return Err(grande());
    }
    // O arquivo pode crescer entre as duas chamadas: a leitura também tem teto.
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|arquivo| arquivo.take(MAX_TORRENT + 1).read_to_end(&mut bytes))
        .map_err(|error| falha(path, error))?;
    if bytes.len() as u64 > MAX_TORRENT {
        return Err(grande());
    }
    Ok(bytes)
}

fn falha(path: &Path, error: std::io::Error) -> Error {
    Error::Disk(format!("{}: {error}", path.display()))
}
