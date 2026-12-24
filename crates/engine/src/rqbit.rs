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
    DhtSessionConfig, ListenerOptions, Magnet, ManagedTorrent, Session, SessionOptions,
    SessionPersistenceConfig, TorrentMetaV1Info, TorrentStatsState, dht::DhtPersistenceConfig,
    limits::LimitsConfig, spawn_utils::BlockingSpawner,
};
use librqbit_tracker_comms::ONLY_LOOPBACK;
use seedpace_core::{
    ArquivoPrevia, Config, Erro, Id, Previa,
    caminho::{self, Regras},
    estado::Situacao,
};

const BYTES_POR_HASH: usize = 20;
/// A librqbit tenta cada par uma vez só por busca. Recomeçar é o que acha quem estava fora do ar.
const PRAZO_DA_BUSCA: Duration = Duration::from_secs(120);
const MAX_NOME: usize = 200;
/// A librqbit pede a cota de um bloco inteiro de 16 KiB por vez. Com um limite menor, ela derruba a conexão.
pub const MENOR_LIMITE: u32 = 16 << 10;

/// Um `.torrent` lido e com todos os nomes conferidos.
pub struct Torrent {
    pub previa: Previa,
    pub ficha: Ficha,
    bytes: Vec<u8>,
}

impl Torrent {
    /// # Errors
    /// `CaminhoRecusado` se algum nome sai da pasta do torrent ou cai no mesmo arquivo de outro; `TorrentInvalido` para o resto.
    pub fn ler(bytes: Vec<u8>, regras: Regras) -> Result<Self, Erro> {
        let invalido = |motivo: &str| Erro::TorrentInvalido(motivo.to_owned());
        // O texto da biblioteca é em inglês e fala do formato, não do que a pessoa fez.
        let meta = librqbit::torrent_from_bytes(&bytes)
            .map_err(|_| invalido("o arquivo não é um .torrent, ou está cortado ou estragado"))?;
        let id = Id(meta.info_hash.0);
        let mut vistos = HashSet::new();
        let trackers: Vec<_> = meta
            .iter_announce()
            .filter_map(|tracker| std::str::from_utf8(tracker.as_ref()).ok())
            .filter(|tracker| !tracker.is_empty() && vistos.insert(tracker.to_owned()))
            .map(ToOwned::to_owned)
            .collect();
        let info = meta.info.data;
        let codificacao = info.detect_encoding();
        let texto = |nome: &[u8]| codificacao.decode(nome).0.into_owned();

        let solto = info.files.is_none();
        if solto && info.name.is_none() {
            // A librqbit gravaria em `torrent-content`, longe do que a conferência do destino olha.
            return Err(invalido("o arquivo não tem nome"));
        }
        let nome = info.name.as_ref().map(|nome| texto(nome.as_ref()));
        let nome = nome
            .filter(|nome| !nome.is_empty())
            .unwrap_or_else(|| id.to_string());
        caminho::validar(&nome, regras)?;

        let mut arquivos = Vec::new();
        let mut total_com_preenchimento: u64 = 0;
        if solto {
            total_com_preenchimento = info.length.unwrap_or(0);
            arquivos.push(ArquivoPrevia {
                indice: 0,
                caminho: PathBuf::from(&nome),
                tamanho: total_com_preenchimento,
            });
        }
        for (indice, arquivo) in info.files.iter().flatten().enumerate() {
            total_com_preenchimento = total_com_preenchimento
                .checked_add(arquivo.length)
                .ok_or_else(|| invalido("a soma dos arquivos não cabe em 64 bits"))?;
            let preenchimento = arquivo
                .attr
                .as_ref()
                .is_some_and(|attr| attr.as_ref().contains(&b'p'));
            if preenchimento {
                continue;
            }
            let componentes: Vec<_> = arquivo
                .path
                .iter()
                .map(|parte| texto(parte.as_ref()))
                .collect();
            arquivos.push(ArquivoPrevia {
                indice,
                caminho: caminho::relativo(&componentes, regras)?,
                tamanho: arquivo.length,
            });
        }

        let caminhos: Vec<_> = arquivos
            .iter()
            .map(|arquivo| arquivo.caminho.clone())
            .collect();
        if let Some(caminho) = caminho::repetido(&caminhos) {
            return Err(Erro::CaminhoRecusado {
                nome: caminho.display().to_string(),
                motivo: "cairia no mesmo arquivo de outro do torrent".to_owned(),
            });
        }

        // A librqbit divide pelo tamanho do pedaço e indexa os hashes sem conferir: zero ou mapa curto derruba a sessão.
        let hashes = info.pieces.as_ref().len();
        let confere = info.piece_length > 0
            && hashes.is_multiple_of(BYTES_POR_HASH)
            && total_com_preenchimento.div_ceil(u64::from(info.piece_length))
                == (hashes / BYTES_POR_HASH) as u64;
        if !confere {
            return Err(invalido("o mapa de pedaços não bate com o tamanho"));
        }
        let tamanho_pedaco = info.piece_length;
        info.validate()
            .map_err(|_| invalido("os nomes ou os tamanhos dentro dele não fazem sentido"))?;

        let ficha = Ficha {
            total_pedacos: (hashes / BYTES_POR_HASH) as u32,
            tamanho_pedaco,
            trackers: trackers.len() as u32,
            magnet: montar_magnet(id, &nome, &trackers),
        };
        let previa = Previa {
            id,
            total: arquivos.iter().map(|arquivo| arquivo.tamanho).sum(),
            raiz: (!solto).then(|| nome.clone()),
            nome,
            arquivos,
        };
        Ok(Self {
            previa,
            ficha,
            bytes,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// O que o painel de detalhe mostra do torrent e não muda.
#[derive(Clone)]
pub struct Ficha {
    pub total_pedacos: u32,
    pub tamanho_pedaco: u32,
    pub trackers: u32,
    pub magnet: String,
}

impl Ficha {
    /// De quem ainda não tem os metadados, ou perdeu a cópia do `.torrent`.
    pub fn sem_metadados(id: Id, magnet: Option<String>) -> Self {
        let magnet = magnet.unwrap_or_else(|| format!("magnet:?xt=urn:btih:{id}"));
        Self {
            total_pedacos: 0,
            tamanho_pedaco: 0,
            trackers: Ima::ler(&magnet).map_or(0, |ima| ima.trackers),
            magnet,
        }
    }
}

fn montar_magnet(id: Id, nome: &str, trackers: &[String]) -> String {
    let mut magnet = format!("magnet:?xt=urn:btih:{id}");
    let campos = trackers.iter().map(|tracker| ("tr", tracker.as_str()));
    for (campo, valor) in std::iter::once(("dn", nome)).chain(campos) {
        magnet.extend(["&", campo, "="]);
        for byte in valor.bytes() {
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
pub struct Ima {
    pub id: Id,
    /// O que o magnet diz. Só vale até os metadados chegarem.
    pub nome: String,
    pub texto: String,
    pub trackers: u32,
}

impl Ima {
    /// # Errors
    /// `TorrentInvalido` se não é um magnet com info hash v1.
    pub fn ler(texto: &str) -> Result<Self, Erro> {
        let texto = sem_escolha_de_arquivos(texto);
        let magnet = Magnet::parse(&texto)
            .map_err(|_| Erro::TorrentInvalido("o magnet está incompleto ou errado".to_owned()))?;
        let id = magnet.as_id20().ok_or_else(|| {
            Erro::TorrentInvalido("o magnet não traz info hash da versão 1".to_owned())
        })?;
        let id = Id(id.0);
        let nome: String = magnet
            .name
            .unwrap_or_default()
            .chars()
            .filter(|letra| !letra.is_control())
            .take(MAX_NOME)
            .collect();
        Ok(Self {
            id,
            nome: if nome.is_empty() {
                id.to_string()
            } else {
                nome
            },
            trackers: magnet.trackers.len() as u32,
            texto,
        })
    }
}

/// Tira o `so=`: quem escolhe arquivos é a pessoa, e a librqbit monta na memória a faixa inteira
/// antes de conferir (`so=0-9999999999` esgotaria a memória).
fn sem_escolha_de_arquivos(magnet: &str) -> String {
    // A leitura de URL ignora quebra de linha e tabulação: "s\no=" também seria `so=`.
    let magnet: String = magnet
        .trim()
        .chars()
        .filter(|letra| !letra.is_control())
        .collect();
    let Some((esquema, campos)) = magnet.split_once('?') else {
        return magnet;
    };
    let campos: Vec<_> = campos
        .split('&')
        .filter(|campo| {
            let nome = campo.split('=').next().unwrap_or_default();
            nome != "so" && !nome.contains('%')
        })
        .collect();
    format!("{esquema}?{}", campos.join("&"))
}

/// Lê a pasta ou o arquivo e devolve os bytes do `.torrent`.
///
/// # Errors
/// Caminho que não dá para ler, tracker que não é `http`, `https` ou `udp`, e nome que o próprio Seedpace recusaria.
pub async fn criar(
    caminho: &Path,
    trackers: Vec<String>,
    tamanho_pedaco: Option<u32>,
) -> Result<Vec<u8>, Erro> {
    let conhecido = |tracker: &str| {
        ["http://", "https://", "udp://"]
            .iter()
            .any(|esquema| tracker.starts_with(esquema))
    };
    if let Some(ruim) = trackers.iter().find(|tracker| !conhecido(tracker)) {
        return Err(Erro::TorrentInvalido(format!(
            "o tracker \"{ruim}\" não começa com http://, https:// ou udp://"
        )));
    }
    // "." e "fotos/.." não têm nome de arquivo, e o nome do torrent sai dele.
    let caminho = std::fs::canonicalize(caminho)
        .map_err(|erro| Erro::Disco(format!("{}: {erro}", caminho.display())))?;
    let opcoes = CreateTorrentOptions {
        name: None,
        trackers,
        piece_length: tamanho_pedaco,
    };
    let mut criado = librqbit::create_torrent(&caminho, opcoes, &BlockingSpawner::new(1))
        .await
        .map_err(do_motor)?;
    corrigir_hashes(&mut criado.meta.info.data)?;
    let bytes = criado.as_bytes().map_err(do_motor)?.to_vec();
    Ok(Torrent::ler(bytes, Regras::deste_sistema())?.bytes)
}

/// A librqbit 9.1.0 acrescenta um hash quando o total é múltiplo exato do pedaço, e esquece o do último
/// pedaço quando o último arquivo lido está vazio.
fn corrigir_hashes(info: &mut TorrentMetaV1Info<ByteBufOwned>) -> Result<(), Erro> {
    let total = info.length.unwrap_or_else(|| {
        let arquivos = info.files.iter().flatten();
        arquivos.map(|arquivo| arquivo.length).sum()
    });
    let certo = total.div_ceil(u64::from(info.piece_length.max(1))) as usize * BYTES_POR_HASH;
    if info.pieces.0.len() < certo {
        return Err(Erro::TorrentInvalido(
            "a pasta tem arquivo vazio, e a librqbit não soube fechar o último pedaço; tire o arquivo vazio e tente de novo"
                .to_owned(),
        ));
    }
    info.pieces.0.truncate(certo);
    Ok(())
}

fn pasta_da_librqbit(estado: &Path) -> PathBuf {
    estado.join("librqbit")
}

/// Onde a librqbit guarda o `.torrent` enquanto ele está na sessão dela.
pub fn copia_do_torrent(estado: &Path, id: Id) -> PathBuf {
    pasta_da_librqbit(estado).join(format!("{id}.torrent"))
}

/// Apaga o mapa de pedaços de um torrent só. Ver `apagar_mapas`.
pub fn apagar_mapa(estado: &Path, id: Id) -> Result<(), Erro> {
    let mapa = pasta_da_librqbit(estado).join(format!("{id}.bitv"));
    match std::fs::remove_file(&mapa) {
        Err(erro) if erro.kind() != ErrorKind::NotFound => {
            Err(Erro::Disco(format!("{}: {erro}", mapa.display())))
        }
        _ => Ok(()),
    }
}

/// Sem os mapas de pedaços, a librqbit confere cada arquivo por inteiro. Com eles, só uma amostra:
/// pouco depois de uma queda, porque ela espera o disco gravar o mapa, mas não os dados.
pub fn apagar_mapas(estado: &Path) -> Result<(), Erro> {
    let pasta = pasta_da_librqbit(estado);
    let falha = |erro: std::io::Error| Erro::Disco(format!("{}: {erro}", pasta.display()));
    let entradas = match std::fs::read_dir(&pasta) {
        Ok(entradas) => entradas,
        Err(erro) if erro.kind() == ErrorKind::NotFound => return Ok(()),
        Err(erro) => return Err(falha(erro)),
    };
    for entrada in entradas {
        let caminho = entrada.map_err(falha)?.path();
        if caminho
            .extension()
            .is_some_and(|extensao| extensao == "bitv")
        {
            std::fs::remove_file(&caminho).map_err(falha)?;
        }
    }
    Ok(())
}

/// Um torrent da lista que a librqbit gravou.
#[derive(serde::Deserialize)]
pub struct Gravado {
    #[serde(rename = "info_hash")]
    pub id: Id,
    #[serde(rename = "output_folder")]
    pub destino: PathBuf,
    #[serde(rename = "only_files")]
    pub arquivos: Option<Vec<usize>>,
}

/// A lista da librqbit só serve para recuperar o que a nossa perdeu.
pub fn lista_gravada(estado: &Path) -> Vec<Gravado> {
    #[derive(serde::Deserialize)]
    struct Lista {
        torrents: HashMap<usize, Gravado>,
    }
    let Ok(bytes) = std::fs::read(pasta_da_librqbit(estado).join("session.json")) else {
        return Vec::new();
    };
    match serde_json::from_slice::<Lista>(&bytes) {
        Ok(lista) => {
            let mut torrents: Vec<_> = lista.torrents.into_iter().collect();
            torrents.sort_by_key(|(numero, _)| *numero);
            torrents.into_iter().map(|(_, torrent)| torrent).collect()
        }
        Err(erro) => {
            tracing::warn!(%erro, "a lista da librqbit está ilegível");
            Vec::new()
        }
    }
}

/// Tira a lista da librqbit do caminho. Se ela mesma restaurasse os torrents, recriaria a pasta que
/// sumiu, cortaria arquivo que cresceu e ficaria presa buscando o `.torrent` que faltasse.
pub fn guardar_lista_a_parte(estado: &Path) -> Result<(), Erro> {
    let lista = pasta_da_librqbit(estado).join("session.json");
    match std::fs::rename(&lista, lista.with_added_extension("anterior")) {
        Err(erro) if erro.kind() != ErrorKind::NotFound => {
            Err(Erro::Disco(format!("{}: {erro}", lista.display())))
        }
        _ => Ok(()),
    }
}

/// Nunca devolve menos que `MENOR_LIMITE`: o estado gravado pode ter sido editado à mão.
fn cota(limite: Option<u32>) -> Option<NonZeroU32> {
    NonZeroU32::new(limite?.max(MENOR_LIMITE))
}

/// Grava a lista de pares permitidos com a rede em 127.0.0.1 e devolve o endereço dela, que é como a
/// librqbit a recebe. Um par daqui pode apresentar outros de fora (PEX), e só essa lista os barra.
fn so_pares_daqui(pasta: &Path) -> Result<String, Erro> {
    let lista = pasta.join("so-local.txt");
    let falha = |motivo: String| Erro::Disco(format!("{}: {motivo}", lista.display()));
    std::fs::create_dir_all(pasta).map_err(|erro| falha(erro.to_string()))?;
    std::fs::write(&lista, "local:127.0.0.0-127.255.255.255\n")
        .map_err(|erro| falha(erro.to_string()))?;
    let inteiro = std::path::absolute(&lista).map_err(|erro| falha(erro.to_string()))?;
    url::Url::from_file_path(inteiro)
        .map(String::from)
        .map_err(|()| falha("o caminho não vira endereço".to_owned()))
}

pub struct Sessao(Arc<Session>);

impl Sessao {
    pub async fn abrir(estado: &Path, config: &Config) -> Result<Self, Erro> {
        let rede = config.rede;
        let estado = pasta_da_librqbit(estado);
        let so_local = rede.escuta.is_loopback();
        let permitidos = so_local.then(|| so_pares_daqui(&estado)).transpose()?;
        let dht = rede.dht.then(|| DhtSessionConfig {
            persistence: Some(DhtPersistenceConfig {
                config_filename: Some(estado.join("dht.json")),
                ..Default::default()
            }),
            ..Default::default()
        });
        let opcoes = SessionOptions {
            dht,
            disable_local_service_discovery: !rede.lsd,
            ipv4_only: rede.escuta.is_ipv4(),
            allowlist_url: permitidos,
            fastresume: true,
            persistence: Some(SessionPersistenceConfig::Json {
                folder: Some(estado),
            }),
            listen: Some(ListenerOptions {
                listen_addr: SocketAddr::new(rede.escuta, rede.porta),
                enable_upnp_port_forwarding: rede.upnp,
                ipv4_only: rede.escuta.is_ipv4(),
                // Em loopback, sem isto, a librqbit anuncia 4240 no lugar da porta real.
                announce_port: (rede.porta != 0).then_some(rede.porta),
                ..Default::default()
            }),
            ratelimits: LimitsConfig {
                download_bps: cota(config.limite_descida),
                upload_bps: cota(config.limite_subida),
            },
            client_name_and_version: Some(format!("Seedpace {}", env!("CARGO_PKG_VERSION"))),
            ..Default::default()
        };
        // Ela segura um arquivo aberto por arquivo de torrent, e o app aberto pelo Finder começa com 256.
        if let Err(erro) = librqbit::try_increase_nofile_limit() {
            tracing::warn!("o limite de arquivos abertos não subiu: {erro:#}");
        }
        let abrir = Session::new_with_opts(config.pasta_padrao.clone(), opcoes);
        let sessao = ONLY_LOOPBACK
            .scope(so_local, abrir)
            .await
            .map_err(do_motor)?;
        Ok(Self(sessao))
    }

    /// Vale na hora, sem mexer nas conexões. Trocar pelo mesmo valor soltaria mais um segundo de cota.
    pub fn limitar(&self, descida: Option<u32>, subida: Option<u32>) {
        let (limites, descida, subida) = (&self.0.ratelimits, cota(descida), cota(subida));
        if limites.get_download_bps() != descida {
            limites.set_download_bps(descida);
        }
        if limites.get_upload_bps() != subida {
            limites.set_upload_bps(subida);
        }
    }

    /// `destino` já vem montado e conferido por `destino::conferir`: aqui a librqbit pode abrir o que existe.
    /// Entra sempre parado: confere os arquivos e espera quem manda iniciar.
    pub async fn adicionar(
        &self,
        torrent: &Torrent,
        destino: &Path,
        arquivos: Option<Vec<usize>>,
    ) -> Result<Punho, Erro> {
        let opcoes = AddTorrentOptions {
            paused: true,
            only_files: arquivos,
            overwrite: true,
            output_folder: Some(destino.to_string_lossy().into_owned()),
            ..Default::default()
        };
        self.0
            .add_torrent(AddTorrent::from_bytes(torrent.bytes.clone()), Some(opcoes))
            .await
            .map_err(do_motor)?
            .into_handle()
            .map(|torrent| Punho(torrent, Api::new(self.0.clone(), None)))
            .ok_or_else(|| Erro::Motor("a librqbit não devolveu o torrent".to_owned()))
    }

    /// Busca os metadados nos pares até achar. Soltar o futuro cancela.
    pub async fn buscar(&self, magnet: &str) -> Result<Vec<u8>, Erro> {
        loop {
            let opcoes = AddTorrentOptions {
                list_only: true,
                ..Default::default()
            };
            let busca = self
                .0
                .add_torrent(AddTorrent::from_url(magnet), Some(opcoes));
            let Ok(resposta) = tokio::time::timeout(PRAZO_DA_BUSCA, busca).await else {
                continue;
            };
            return match resposta.map_err(do_motor)? {
                AddTorrentResponse::ListOnly(lista) => Ok(lista.torrent_bytes.to_vec()),
                _ => Err(Erro::Motor(
                    "a librqbit não devolveu os metadados".to_owned(),
                )),
            };
        }
    }

    /// Tira da librqbit sem tocar nos arquivos baixados. Apaga o `.torrent` e o mapa de pedaços dela.
    pub async fn esquecer(&self, punho: &Punho) {
        // Sem apagar arquivos, ela só falha se o torrent já não está lá.
        if let Err(erro) = self.0.delete(punho.0.id().into(), false).await {
            tracing::warn!("a librqbit não esqueceu o torrent: {erro:#}");
        }
    }

    pub async fn pausar(&self, punho: &Punho) -> Result<(), Erro> {
        self.0.pause(&punho.0).await.map_err(do_motor)
    }

    pub async fn iniciar(&self, punho: &Punho) -> Result<(), Erro> {
        self.0.unpause(&punho.0).await.map_err(do_motor)
    }

    pub async fn escolher(&self, punho: &Punho, arquivos: &[usize]) -> Result<(), Erro> {
        self.0
            .update_only_files(&punho.0, &arquivos.iter().copied().collect())
            .await
            .map_err(do_motor)
    }

    pub async fn fechar(&self) {
        self.0.stop().await;
    }
}

/// Um torrent dentro da librqbit. O mapa de pedaços só sai pela `Api` dela.
#[derive(Clone)]
pub struct Punho(Arc<ManagedTorrent>, Api);

/// O que a librqbit informa sobre um torrent agora.
pub struct Leitura {
    pub situacao: Situacao,
    pub concluido: bool,
    /// Durante a conferência, quanto já foi conferido.
    pub baixado: u64,
    /// Só do período ativo. `None` fora dele.
    pub enviado: Option<u64>,
    pub descida: u64,
    pub subida: u64,
    pub pares: u32,
    /// Bytes de cada arquivo, pelo índice no torrent. Vazio durante a conferência e com erro.
    pub por_arquivo: Vec<u64>,
}

impl Leitura {
    /// De quem não está na librqbit.
    pub fn de_fora(situacao: Situacao) -> Self {
        Self {
            situacao,
            concluido: false,
            baixado: 0,
            enviado: None,
            descida: 0,
            subida: 0,
            pares: 0,
            por_arquivo: Vec::new(),
        }
    }
}

impl Punho {
    pub fn ler(&self) -> Leitura {
        let numeros = self.0.stats();
        let situacao = match numeros.state {
            TorrentStatsState::Initializing { .. } => Situacao::Conferindo,
            TorrentStatsState::Live => Situacao::Ativo,
            TorrentStatsState::Paused => Situacao::Pausado,
            TorrentStatsState::Error => Situacao::Falhou(numeros.error.unwrap_or_default()),
        };
        let vivo = numeros.live.as_ref();
        Leitura {
            situacao,
            concluido: numeros.finished,
            baixado: numeros.progress_bytes,
            enviado: vivo.map(|_| numeros.uploaded_bytes),
            descida: vivo.map_or(0, |vivo| vivo.download_speed.as_bytes()),
            subida: vivo.map_or(0, |vivo| vivo.upload_speed.as_bytes()),
            pares: vivo.map_or(0, |vivo| vivo.snapshot.peer_stats.live),
            por_arquivo: numeros.file_progress,
        }
    }

    /// Mapa de pedaços reduzido. Vazio durante a conferência e com erro, quando a librqbit não tem o mapa.
    pub fn mapa(&self, celulas: usize) -> Vec<u8> {
        let Ok((tem, total)) = self.1.api_dump_haves(self.0.id().into()) else {
            return Vec::new();
        };
        reduzir(total as usize, celulas, |pedaco| tem[pedaco])
    }
}

/// Quanto de cada célula já chegou: 255 só com tudo, 0 só sem nada. Com menos pedaços que células,
/// cada pedaço cobre várias.
fn reduzir(total: usize, celulas: usize, tem: impl Fn(usize) -> bool) -> Vec<u8> {
    let nivel = |celula: usize| {
        // Régua em que cada célula mede `total` e cada pedaço mede `celulas`: tudo fica inteiro.
        let (inicio, fim) = (celula * total, (celula + 1) * total);
        let cheio: usize = (inicio / celulas..fim.div_ceil(celulas))
            .filter(|pedaco| tem(*pedaco))
            .map(|pedaco| fim.min((pedaco + 1) * celulas) - inicio.max(pedaco * celulas))
            .sum();
        if cheio == 0 {
            return 0;
        }
        (cheio * 255 / total).max(1) as u8
    };
    (0..celulas).map(nivel).collect()
}

fn do_motor(erro: impl std::fmt::Display) -> Erro {
    // `{:#}` mostra a cadeia inteira de causas do anyhow.
    Erro::Motor(format!("{erro:#}"))
}

#[cfg(test)]
#[path = "../tests/support/mod.rs"]
mod support;

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use seedpace_core::Rede;

    #[test]
    fn so_local_descarta_par_de_fora_venha_do_tracker_ou_de_outro_par() {
        support::com_rede(|| async {
            let _vizinho = support::TrackerHostil::iniciar();
            let temporaria = support::pasta_temporaria();
            let raiz = temporaria.path();
            let origem = support::gerar_arquivos(raiz, "fotos-da-serra", 1000);
            let trackers = vec![support::TrackerHostil::url("vizinho")];
            let bytes = criar(&origem, trackers, None).await.unwrap();
            let torrent = Torrent::ler(bytes, Regras::deste_sistema()).unwrap();
            let config = Config::nova(raiz.into(), Rede::so_local(support::PORTA_CLIENTE));
            let sessao = Sessao::abrir(&raiz.join("com espaço e #"), &config)
                .await
                .unwrap();
            let punho = sessao.adicionar(&torrent, raiz, None).await.unwrap();

            // Do tracker, antes de qualquer conexão: o magnet conecta sem olhar a lista de permitidos.
            let mut pares = sessao
                .0
                .make_peer_rx_managed_torrent(&punho.0, false)
                .unwrap();
            assert_eq!(pares.next().await.unwrap().to_string(), "127.0.0.1:9");

            // De outro par (PEX): quem barra é a lista de permitidos da sessão.
            let permitidos = sessao.0.allowlist.as_ref().unwrap();
            assert!(permitidos.has("127.0.0.1".parse().unwrap()));
            for fora in ["192.0.2.1", "128.0.0.0", "::1", "2001:db8::1"] {
                assert!(!permitidos.has(fora.parse().unwrap()), "{fora}");
            }
            sessao.fechar().await;
        });
    }

    fn texto(valor: &str) -> String {
        format!("{}:{valor}", valor.len())
    }

    /// `.torrent` escrito à mão, com um hash por pedaço de 16 KiB.
    fn torrent(nome: &str, arquivos: &[(&[&str], u64, &str)]) -> Vec<u8> {
        let total: u64 = arquivos.iter().map(|(_, tamanho, _)| tamanho).sum();
        let lista: String = arquivos
            .iter()
            .map(|(partes, tamanho, extra)| {
                let partes: String = partes.iter().map(|parte| texto(parte)).collect();
                format!("d{extra}6:lengthi{tamanho}e4:pathl{partes}ee")
            })
            .collect();
        let pedacos = "h".repeat(total.div_ceil(16384) as usize * 20);
        format!(
            "d4:infod5:filesl{lista}e4:name{}12:piece lengthi16384e6:pieces{}ee",
            texto(nome),
            texto(&pedacos)
        )
        .into_bytes()
    }

    fn ler(bytes: Vec<u8>) -> Result<Previa, Erro> {
        Torrent::ler(bytes, Regras::unix()).map(|torrent| torrent.previa)
    }

    #[test]
    fn previa_traz_raiz_arquivos_e_total() {
        let previa = ler(torrent(
            "fotos-da-serra",
            &[(&["dia 1", "a.jpg"], 20_000, ""), (&["leia-me.txt"], 5, "")],
        ))
        .unwrap();
        assert_eq!(previa.raiz.as_deref(), Some("fotos-da-serra"));
        assert_eq!(previa.total, 20_005);
        assert_eq!(previa.arquivos[0].caminho, Path::new("dia 1").join("a.jpg"));
    }

    #[test]
    fn preenchimento_some_da_lista_e_os_indices_continuam_os_do_torrent() {
        let previa = ler(torrent(
            "disco-ao-vivo-flac",
            &[
                (&["1.flac"], 16_000, ""),
                (&[".pad", "384"], 384, "4:attr1:p"),
                (&["2.flac"], 100, ""),
            ],
        ))
        .unwrap();
        let indices: Vec<_> = previa
            .arquivos
            .iter()
            .map(|arquivo| arquivo.indice)
            .collect();
        assert_eq!((indices, previa.total), (vec![0, 2], 16_100));
    }

    #[test]
    fn nome_vazio_vira_o_info_hash() {
        let previa = ler(torrent("", &[(&["a.txt"], 1, "")])).unwrap();
        assert_eq!(previa.raiz, Some(previa.id.to_string()));
    }

    #[test]
    fn nome_perigoso_e_recusado_na_raiz_e_nos_arquivos() {
        let casos = [
            torrent("..", &[(&["a"], 1, "")]),
            torrent("/etc", &[(&["a"], 1, "")]),
            torrent("x", &[(&["..", "a"], 1, "")]),
            torrent("x", &[(&["a/../../b"], 1, "")]),
            torrent("x", &[(&["a\nb"], 1, "")]),
            torrent("x", &[(&["", "a"], 1, "")]),
        ];
        for caso in casos {
            let erro = ler(caso).unwrap_err();
            assert!(matches!(erro, Erro::CaminhoRecusado { .. }), "{erro}");
        }
    }

    #[test]
    fn nomes_que_viram_o_mesmo_arquivo_no_disco_sao_recusados() {
        let casos = [
            [&["IMG.jpg"][..], &["img.jpg"][..]],
            [&["Dia 1", "a.jpg"], &["dia 1", "A.jpg"]],
            [&["caf\u{e9}.jpg"], &["cafe\u{301}.jpg"]],
        ];
        for [um, outro] in casos {
            let erro = ler(torrent("fotos", &[(um, 1, ""), (outro, 1, "")])).unwrap_err();
            assert!(matches!(erro, Erro::CaminhoRecusado { .. }), "{erro}");
        }
    }

    #[test]
    fn torrent_malformado_e_recusado_sem_derrubar_o_processo() {
        let pedaco_zero = b"d4:infod6:lengthi1e4:name1:x12:piece lengthi0e6:pieces0:ee".to_vec();
        let hashes_de_menos = b"d4:infod6:lengthi99999999e4:name1:x12:piece lengthi1e6:pieces20:hhhhhhhhhhhhhhhhhhhhee".to_vec();
        let sem_tamanho = b"d4:infod4:name1:x12:piece lengthi1e6:pieces0:ee".to_vec();
        let solto_sem_nome =
            b"d4:infod6:lengthi1e12:piece lengthi1e6:pieces20:hhhhhhhhhhhhhhhhhhhhee".to_vec();
        let gigante = torrent("x", &[(&["a"], 1, "")]);
        let gigante = String::from_utf8(gigante).unwrap().replace(
            "6:lengthi1e4:pathl1:ae",
            "6:lengthi18446744073709551615e4:pathl1:aeed6:lengthi1e4:pathl1:be",
        );
        for ruim in [
            pedaco_zero,
            hashes_de_menos,
            sem_tamanho,
            solto_sem_nome,
            gigante.into_bytes(),
            b"d4:info".to_vec(),
            vec![],
        ] {
            let erro = ler(ruim).unwrap_err();
            assert!(matches!(erro, Erro::TorrentInvalido(_)), "{erro}");
        }
    }

    const HASH: &str = "0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

    #[test]
    fn magnet_traz_id_nome_e_trackers() {
        let ima = Ima::ler(&format!(
            " magnet:?xt=urn:btih:{HASH}&dn=fotos+da%0Aserra&tr=http://127.0.0.1:4250/announce%3Fa%3D1\n"
        ))
        .unwrap();
        assert_eq!(ima.id.to_string(), HASH);
        assert_eq!(ima.nome, "fotos daserra", "sem a quebra de linha");
        assert_eq!(ima.trackers, 1);
    }

    #[test]
    fn magnet_montado_volta_igual_mesmo_com_sinais_no_nome_e_no_tracker() {
        let nome = "É 100% & meu=nome #1";
        let tracker = "http://127.0.0.1:4250/announce?chave=a&b=c".to_owned();
        let id = HASH.parse().unwrap();
        let magnet = montar_magnet(id, nome, std::slice::from_ref(&tracker));
        let lido = Magnet::parse(&magnet).unwrap();
        assert_eq!(lido.trackers, [tracker]);
        assert_eq!(Ima::ler(&magnet).unwrap().nome, nome);
    }

    #[test]
    fn limite_editado_a_mao_nao_fica_abaixo_de_um_bloco() {
        assert_eq!(cota(None), None);
        assert_eq!(cota(Some(0)), NonZeroU32::new(MENOR_LIMITE));
        assert_eq!(cota(Some(1 << 20)), NonZeroU32::new(1 << 20));
    }

    #[test]
    fn mapa_reduzido_so_enche_com_tudo_e_so_seca_sem_nada() {
        assert_eq!(reduzir(2, 4, |pedaco| pedaco == 1), [0, 0, 255, 255]);
        assert_eq!(reduzir(3, 2, |pedaco| pedaco == 0), [170, 0]);
        assert_eq!(reduzir(3, 2, |_| true), [255, 255]);
        assert_eq!(reduzir(10_000, 2, |pedaco| pedaco == 0), [1, 0]);
        assert_eq!(reduzir(10_000, 2, |pedaco| pedaco != 0), [254, 255]);
        assert_eq!(reduzir(0, 2, |_| true), [0, 0]);
    }

    #[test]
    fn magnet_sem_nome_mostra_o_info_hash() {
        let ima = Ima::ler(&format!("magnet:?xt=urn:btih:{HASH}")).unwrap();
        assert_eq!((ima.nome.as_str(), ima.trackers), (HASH, 0));
    }

    #[test]
    fn faixa_de_arquivos_gigante_no_magnet_nao_esgota_a_memoria() {
        for nome in ["so", "s\no", "%73o", "s%6F"] {
            let ima = Ima::ler(&format!(
                "magnet:?{nome}=0-18446744073709551614&xt=urn:btih:{HASH}"
            ))
            .unwrap();
            assert_eq!(ima.texto, format!("magnet:?xt=urn:btih:{HASH}"));
        }
    }

    #[test]
    fn magnet_malformado_ou_so_da_versao_2_e_recusado() {
        let v2 = format!("magnet:?xt=urn:btmh:1220{}", "0f".repeat(32));
        for ruim in ["", "magnet:", "magnet:?dn=x", "http://exemplo.test/a", &v2] {
            assert!(
                matches!(Ima::ler(ruim), Err(Erro::TorrentInvalido(_))),
                "{ruim}"
            );
        }
    }
}
