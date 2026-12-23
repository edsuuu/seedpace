//! O que o Correnteza guarda em disco: a lista, a cópia de cada `.torrent` e a trava de instância.

use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{ErrorKind, Read, Write},
    path::{Path, PathBuf},
};

use correnteza_nucleo::{Adicao, Config, Erro, Id, Retrato, caminho::Regras, estado::Intencao};
use serde::{Deserialize, Serialize};

use crate::rqbit::{self, Torrent};

const MAX_TORRENT: u64 = 32 << 20;
const RETRATO: &str = "retrato.json";

/// O último retrato gravado em `pasta`, sem abrir o motor nem pegar a trava. `None` se nunca houve um.
///
/// # Errors
/// `Disco` se o arquivo existe e não pode ser lido.
pub fn ultimo_retrato(pasta: &Path) -> Result<Option<Retrato>, Erro> {
    let caminho = pasta.join(RETRATO);
    let bytes = match std::fs::read(&caminho) {
        Ok(bytes) => bytes,
        Err(erro) if erro.kind() == ErrorKind::NotFound => return Ok(None),
        Err(erro) => return Err(falha(&caminho, erro)),
    };
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|erro| Erro::Disco(format!("{}: {erro}", caminho.display())))
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Estado {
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
    pub nome: String,
    pub magnet: Option<String>,
    /// Pedido que veio junto do magnet e vale quando os metadados chegarem.
    pub adicao: Option<Adicao>,
    /// Pasta escolhida, sem a subpasta do torrent. `None` até um destino ser aceito.
    pub pasta: Option<PathBuf>,
    /// Índices de `ArquivoPrevia`. `None` são todos.
    pub arquivos: Option<Vec<usize>>,
    /// Índices dos arquivos que já estavam no destino antes de adicionar.
    pub ja_existiam: Vec<usize>,
    /// A librqbit já criou a pasta do torrent. Se ela sumir, é erro, e não motivo para baixar tudo de novo.
    pub colocado: bool,
    pub intencao: Intencao,
    pub enviado: u64,
    pub adicionado_em: u64,
    pub concluido_em: Option<u64>,
}

pub struct Guarda {
    pasta: PathBuf,
    /// O sistema solta a trava quando o arquivo fecha, inclusive se o processo morrer.
    trava: File,
    ultimo: Vec<u8>,
}

impl Guarda {
    /// Pega a trava e lê o estado. O estado volta `None` no primeiro uso ou se nada pôde ser lido.
    /// Vindo do `.bak`, volta com `sessao_aberta`: não dá para confiar no que veio depois dele.
    ///
    /// # Errors
    /// `EstadoEmUso` se outro processo tem a trava; `Disco` se a pasta não serve.
    pub fn abrir(pasta: &Path) -> Result<(Self, Option<Estado>), Erro> {
        criar_pasta(pasta)?;
        criar_pasta(&pasta.join("torrents"))?;
        let trava = pasta.join("trava");
        let arquivo = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&trava)
            .map_err(|erro| falha(&trava, erro))?;
        match arquivo.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(Erro::EstadoEmUso),
            Err(TryLockError::Error(erro)) => return Err(falha(&trava, erro)),
        }
        let guarda = Self {
            pasta: pasta.to_owned(),
            trava: arquivo,
            ultimo: Vec::new(),
        };
        let mut estado = ler_ou_separar(&guarda.principal())?;
        if estado.is_none() {
            estado = ler_ou_separar(&guarda.reserva())?;
            if let Some(estado) = &mut estado {
                estado.sessao_aberta = true;
            }
        }
        Ok((guarda, estado))
    }

    pub fn soltar(&self) {
        // Se falhar, o sistema solta quando o arquivo fechar.
        self.trava.unlock().ok();
    }

    /// Só volta depois que o disco confirmou. Se nada mudou desde a última vez, não grava.
    pub fn gravar(&mut self, estado: &Estado) -> Result<(), Erro> {
        let bytes = serde_json::to_vec_pretty(estado)
            .map_err(|erro| Erro::Disco(format!("o estado não pôde ser gravado: {erro}")))?;
        if bytes == self.ultimo {
            return Ok(());
        }
        let principal = self.principal();
        let novo = escrever_ao_lado(&principal, &bytes)?;
        // Uma queda entre as duas trocas deixa só o `.bak`, que é o estado anterior inteiro.
        match std::fs::rename(&principal, self.reserva()) {
            Err(erro) if erro.kind() != ErrorKind::NotFound => {
                return Err(falha(&principal, erro));
            }
            _ => {}
        }
        std::fs::rename(&novo, &principal).map_err(|erro| falha(&principal, erro))?;
        sincronizar_pasta(&self.pasta)?;
        self.ultimo = bytes;
        Ok(())
    }

    /// Cópia para `correnteza lista`. Não espera o disco: se estragar, o motor grava outra.
    pub fn gravar_retrato(&self, retrato: &Retrato) {
        let caminho = self.pasta.join(RETRATO);
        let novo = caminho.with_added_extension("tmp");
        let gravado = serde_json::to_vec(retrato)
            .map_err(std::io::Error::from)
            .and_then(|bytes| std::fs::write(&novo, bytes))
            .and_then(|()| std::fs::rename(&novo, &caminho));
        if let Err(erro) = gravado {
            tracing::warn!(%erro, "o retrato não foi gravado");
        }
    }

    pub fn guardar_torrent(&self, torrent: &Torrent) -> Result<(), Erro> {
        let caminho = self.caminho_do_torrent(torrent.previa.id);
        let novo = escrever_ao_lado(&caminho, torrent.bytes())?;
        std::fs::rename(&novo, &caminho).map_err(|erro| falha(&caminho, erro))?;
        sincronizar_pasta(&self.pasta.join("torrents"))
    }

    /// Lê a nossa cópia. Se ela sumiu ou estragou, refaz a partir da que a librqbit guarda.
    pub fn torrent(&self, id: Id) -> Result<Torrent, Erro> {
        let ler = |caminho: &Path| {
            Torrent::ler(ler_com_teto(caminho)?, Regras::deste_sistema()).and_then(|torrent| {
                if torrent.previa.id == id {
                    return Ok(torrent);
                }
                Err(Erro::TorrentInvalido("é de outro torrent".to_owned()))
            })
        };
        if let Ok(torrent) = ler(&self.caminho_do_torrent(id)) {
            return Ok(torrent);
        }
        let torrent = ler(&rqbit::copia_do_torrent(&self.pasta, id)).map_err(|_| {
            Erro::Disco(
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
        for caminho in [
            self.caminho_do_torrent(id),
            rqbit::copia_do_torrent(&self.pasta, id),
        ] {
            if let Err(erro) = std::fs::remove_file(&caminho)
                && erro.kind() != ErrorKind::NotFound
            {
                tracing::warn!(%id, %erro, "a cópia do .torrent não foi apagada");
            }
        }
    }

    /// Obriga a librqbit a conferir cada pedaço na próxima vez que receber o torrent.
    pub fn apagar_mapa(&self, id: Id) -> Result<(), Erro> {
        rqbit::apagar_mapa(&self.pasta, id)
    }

    fn principal(&self) -> PathBuf {
        self.pasta.join("correnteza.json")
    }

    fn reserva(&self) -> PathBuf {
        self.pasta.join("correnteza.json.bak")
    }

    fn caminho_do_torrent(&self, id: Id) -> PathBuf {
        self.pasta.join("torrents").join(format!("{id}.torrent"))
    }
}

/// Estado ilegível não é apagado nem sobrescrito: fica ao lado, como `.corrompido`.
fn ler_ou_separar(caminho: &Path) -> Result<Option<Estado>, Erro> {
    let bytes = match std::fs::read(caminho) {
        Ok(bytes) => bytes,
        Err(erro) if erro.kind() == ErrorKind::NotFound => return Ok(None),
        Err(erro) => return Err(falha(caminho, erro)),
    };
    let erro = match serde_json::from_slice(&bytes) {
        Ok(estado) => return Ok(Some(estado)),
        Err(erro) => erro,
    };
    let separado = caminho.with_added_extension("corrompido");
    tracing::error!(%erro, arquivo = %separado.display(), "estado ilegível guardado à parte");
    std::fs::rename(caminho, &separado).map_err(|erro| falha(caminho, erro))?;
    Ok(None)
}

/// Grava em `<caminho>.tmp` e espera o disco. Quem chama troca pelo definitivo.
fn escrever_ao_lado(caminho: &Path, bytes: &[u8]) -> Result<PathBuf, Erro> {
    let temporario = caminho.with_added_extension("tmp");
    File::create(&temporario)
        .and_then(|mut arquivo| {
            arquivo.write_all(bytes)?;
            arquivo.sync_all()
        })
        .map_err(|erro| falha(&temporario, erro))?;
    Ok(temporario)
}

/// Sem isto, a troca de nome pode não sobreviver a uma queda de energia.
#[cfg(unix)]
fn sincronizar_pasta(pasta: &Path) -> Result<(), Erro> {
    File::open(pasta)
        .and_then(|pasta| pasta.sync_all())
        .map_err(|erro| falha(pasta, erro))
}

/// O Windows não abre pasta como arquivo.
#[cfg(not(unix))]
fn sincronizar_pasta(_pasta: &Path) -> Result<(), Erro> {
    Ok(())
}

/// Só a pessoa lê: URL de tracker pode trazer chave pessoal.
fn criar_pasta(pasta: &Path) -> Result<(), Erro> {
    std::fs::create_dir_all(pasta).map_err(|erro| falha(pasta, erro))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(pasta, std::fs::Permissions::from_mode(0o700))
            .map_err(|erro| falha(pasta, erro))?;
    }
    Ok(())
}

pub fn ler_com_teto(caminho: &Path) -> Result<Vec<u8>, Erro> {
    let grande = || Erro::TorrentInvalido(format!("{} passa de 32 MiB", caminho.display()));
    let dados = std::fs::metadata(caminho).map_err(|erro| falha(caminho, erro))?;
    if !dados.is_file() {
        return Err(Erro::Disco(format!(
            "{} não é um arquivo",
            caminho.display()
        )));
    }
    if dados.len() > MAX_TORRENT {
        return Err(grande());
    }
    // O arquivo pode crescer entre as duas chamadas: a leitura também tem teto.
    let mut bytes = Vec::new();
    File::open(caminho)
        .and_then(|arquivo| arquivo.take(MAX_TORRENT + 1).read_to_end(&mut bytes))
        .map_err(|erro| falha(caminho, erro))?;
    if bytes.len() as u64 > MAX_TORRENT {
        return Err(grande());
    }
    Ok(bytes)
}

fn falha(caminho: &Path, erro: std::io::Error) -> Erro {
    Erro::Disco(format!("{}: {erro}", caminho.display()))
}
