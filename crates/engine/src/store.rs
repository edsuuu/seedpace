//! O que o Seedpace guarda em disco: a lista, a cópia de cada `.torrent` e a trava de instância.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use seedpace_core::{AddOptions, Config, Error, Id, Snapshot, path::Rules, state::Intent};
use serde::{Deserialize, Serialize};

use crate::rqbit::{self, Torrent};

const MAX_TORRENT: u64 = 32 << 20;
const SNAPSHOT: &str = "retrato.json";

/// O último retrato gravado em `dir`, sem abrir o motor nem pegar a trava. `None` se nunca houve um.
///
/// # Errors
/// `Disk` se o arquivo existe e não pode ser lido.
pub fn last_snapshot(dir: &Path) -> Result<Option<Snapshot>, Error> {
    let path = dir.join(SNAPSHOT);
    let bytes = match std::fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failure(&path, error)),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| Error::Disk(format!("{}: {error}", path.display())))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SavedState {
    /// Ligada enquanto o motor roda. Encontrada ligada ao abrir, a sessão anterior não fechou direito.
    pub session_open: bool,
    pub config: Config,
    /// Na ordem da fila.
    pub torrents: Vec<Record>,
}

/// O que não se perde de um torrent quando o app fecha ou cai.
#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: Id,
    pub name: String,
    pub magnet: Option<String>,
    /// Pedido que veio junto do magnet e vale quando os metadados chegarem.
    pub pending_add: Option<AddOptions>,
    /// Pasta escolhida, sem a subpasta do torrent. `None` até um destino ser aceito.
    pub dir: Option<PathBuf>,
    /// Índices de `PreviewFile`. `None` são todos.
    pub files: Option<Vec<usize>>,
    /// Índices dos arquivos que já estavam no destino antes de adicionar.
    pub preexisting: Vec<usize>,
    /// A librqbit já criou a pasta do torrent. Se ela sumir, é erro, e não motivo para baixar tudo de novo.
    pub placed: bool,
    pub intent: Intent,
    pub uploaded: u64,
    pub added_at: u64,
    pub completed_at: Option<u64>,
}

pub struct Store {
    dir: PathBuf,
    /// O sistema solta a trava quando o arquivo fecha, inclusive se o processo morrer.
    lock_file: File,
    last: Vec<u8>,
}

impl Store {
    /// Pega a trava e lê o estado. O estado volta `None` no primeiro uso ou se nada pôde ser lido.
    /// Vindo do `.bak`, volta com `session_open`: não dá para confiar no que veio depois dele.
    ///
    /// # Errors
    /// `StateInUse` se outro processo tem a trava; `Disk` se a pasta não serve.
    pub fn open(dir: &Path) -> Result<(Self, Option<SavedState>), Error> {
        create_dir(dir)?;
        create_dir(&dir.join("torrents"))?;
        let lock_file = dir.join("trava");
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&lock_file)
            .map_err(|error| failure(&lock_file, error))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Error::StateInUse),
            Err(TryLockError::Error(error)) => return Err(failure(&lock_file, error)),
        }
        let store = Self {
            dir: dir.to_owned(),
            lock_file: file,
            last: Vec::new(),
        };
        let mut state = read_or_set_aside(&store.main_path())?;
        if state.is_none() {
            state = read_or_set_aside(&store.backup_path())?;
            if let Some(state) = &mut state {
                state.session_open = true;
            }
        }
        Ok((store, state))
    }

    pub fn release(&self) {
        // Se falhar, o sistema solta quando o arquivo fechar.
        self.lock_file.unlock().ok();
    }

    /// Só volta depois que o disco confirmou. Se nada mudou desde a última vez, não grava.
    pub fn save(&mut self, state: &SavedState) -> Result<(), Error> {
        let bytes = serde_json::to_vec_pretty(state)
            .map_err(|error| Error::Disk(format!("o estado não pôde ser gravado: {error}")))?;
        if bytes == self.last {
            return Ok(());
        }
        let main_path = self.main_path();
        let new = write_beside(&main_path, &bytes)?;
        // Uma queda entre as duas trocas deixa só o `.bak`, que é o estado anterior inteiro.
        match std::fs::rename(&main_path, self.backup_path()) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(failure(&main_path, error));
            }
            _ => {}
        }
        std::fs::rename(&new, &main_path).map_err(|error| failure(&main_path, error))?;
        sync_dir(&self.dir)?;
        self.last = bytes;
        Ok(())
    }

    /// Cópia para `seedpace list`. Não espera o disco: se estragar, o motor grava outra.
    pub fn save_snapshot(&self, snapshot: &Snapshot) {
        let path = self.dir.join(SNAPSHOT);
        let new = path.with_added_extension("tmp");
        let saved = serde_json::to_vec(snapshot)
            .map_err(std::io::Error::from)
            .and_then(|bytes| std::fs::write(&new, bytes))
            .and_then(|()| std::fs::rename(&new, &path));
        if let Err(error) = saved {
            tracing::warn!(%error, "o retrato não foi gravado");
        }
    }

    pub fn store_torrent(&self, torrent: &Torrent) -> Result<(), Error> {
        let path = self.torrent_path(torrent.preview.id);
        let new = write_beside(&path, torrent.bytes())?;
        std::fs::rename(&new, &path).map_err(|error| failure(&path, error))?;
        sync_dir(&self.dir.join("torrents"))
    }

    /// Lê a nossa cópia. Se ela sumiu ou estragou, refaz a partir da que a librqbit guarda.
    pub fn torrent(&self, id: Id) -> Result<Torrent, Error> {
        let read = |path: &Path| {
            Torrent::parse(read_capped(path)?, Rules::for_this_system()).and_then(|torrent| {
                if torrent.preview.id == id {
                    return Ok(torrent);
                }
                Err(Error::InvalidTorrent("é de outro torrent".to_owned()))
            })
        };
        if let Ok(torrent) = read(&self.torrent_path(id)) {
            return Ok(torrent);
        }
        let torrent = read(&rqbit::torrent_copy(&self.dir, id)).map_err(|_| {
            Error::Disk(
                "a cópia do .torrent sumiu ou estragou; adicione o .torrent de novo na mesma pasta"
                    .to_owned(),
            )
        })?;
        self.store_torrent(&torrent)?;
        Ok(torrent)
    }

    /// Apaga a nossa cópia e a da librqbit, que só apaga a dela se o torrent está na sessão.
    /// Uma cópia que sobra não atrapalha: só a lista diz quais torrents existem.
    pub fn delete_torrent(&self, id: Id) {
        for path in [self.torrent_path(id), rqbit::torrent_copy(&self.dir, id)] {
            if let Err(error) = std::fs::remove_file(&path)
                && error.kind() != ErrorKind::NotFound
            {
                tracing::warn!(%id, %error, "a cópia do .torrent não foi apagada");
            }
        }
    }

    /// Obriga a librqbit a conferir cada pedaço na próxima vez que receber o torrent.
    pub fn delete_piece_map(&self, id: Id) -> Result<(), Error> {
        rqbit::delete_piece_map(&self.dir, id)
    }

    fn main_path(&self) -> PathBuf {
        self.dir.join("correnteza.json")
    }

    fn backup_path(&self) -> PathBuf {
        self.dir.join("correnteza.json.bak")
    }

    fn torrent_path(&self, id: Id) -> PathBuf {
        self.dir.join("torrents").join(format!("{id}.torrent"))
    }
}

/// Estado ilegível não é apagado nem sobrescrito: fica ao lado, como `.corrompido`.
fn read_or_set_aside(path: &Path) -> Result<Option<SavedState>, Error> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failure(path, error)),
    };
    let error = match serde_json::from_slice(&bytes) {
        Ok(state) => return Ok(Some(state)),
        Err(error) => error,
    };
    let set_aside = path.with_added_extension("corrompido");
    tracing::error!(%error, file = %set_aside.display(), "estado ilegível guardado à parte");
    std::fs::rename(path, &set_aside).map_err(|error| failure(path, error))?;
    Ok(None)
}

/// Grava em `<path>.tmp` e espera o disco. Quem chama troca pelo definitivo.
fn write_beside(path: &Path, bytes: &[u8]) -> Result<PathBuf, Error> {
    let temp_path = path.with_added_extension("tmp");
    File::create(&temp_path)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .map_err(|error| failure(&temp_path, error))?;
    Ok(temp_path)
}

/// Sem isto, a troca de nome pode não sobreviver a uma queda de energia.
#[cfg(unix)]
fn sync_dir(dir: &Path) -> Result<(), Error> {
    File::open(dir)
        .and_then(|dir| dir.sync_all())
        .map_err(|error| failure(dir, error))
}

/// O Windows não abre pasta como arquivo.
#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> Result<(), Error> {
    Ok(())
}

/// Só a pessoa lê: URL de tracker pode trazer chave pessoal.
fn create_dir(dir: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(dir).map_err(|error| failure(dir, error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| failure(dir, error))?;
    }
    Ok(())
}

pub fn read_capped(path: &Path) -> Result<Vec<u8>, Error> {
    let too_big = || Error::InvalidTorrent(format!("{} passa de 32 MiB", path.display()));
    let file_metadata = std::fs::metadata(path).map_err(|error| failure(path, error))?;
    if !file_metadata.is_file() {
        return Err(Error::Disk(format!("{} não é um arquivo", path.display())));
    }
    if file_metadata.len() > MAX_TORRENT {
        return Err(too_big());
    }
    // O arquivo pode crescer entre as duas chamadas: a leitura também tem teto.
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_TORRENT + 1).read_to_end(&mut bytes))
        .map_err(|error| failure(path, error))?;
    if bytes.len() as u64 > MAX_TORRENT {
        return Err(too_big());
    }
    Ok(bytes)
}

fn failure(path: &Path, error: std::io::Error) -> Error {
    Error::Disk(format!("{}: {error}", path.display()))
}
