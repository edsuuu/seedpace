//! Único arquivo que fala com a librqbit.

use std::{
    collections::HashMap,
    io::ErrorKind,
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

use correnteza_nucleo::{
    ArquivoPrevia, Erro, Id, Previa, Rede,
    caminho::{self, Regras},
    estado::Situacao,
};
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, DhtSessionConfig,
    ListenerOptions, Magnet, ManagedTorrent, Session, SessionOptions, SessionPersistenceConfig,
    TorrentStatsState, dht::DhtPersistenceConfig, spawn_utils::BlockingSpawner,
};

const BYTES_POR_HASH: usize = 20;
/// A librqbit tenta cada par uma vez só por busca. Recomeçar é o que acha quem estava fora do ar.
const PRAZO_DA_BUSCA: Duration = Duration::from_secs(120);
const MAX_NOME: usize = 200;

/// Um `.torrent` lido e com todos os nomes conferidos.
pub struct Torrent {
    pub previa: Previa,
    bytes: Vec<u8>,
}

impl Torrent {
    /// # Errors
    /// `CaminhoRecusado` se algum nome sai da pasta do torrent ou cai no mesmo arquivo de outro; `TorrentInvalido` para o resto.
    pub fn ler(bytes: Vec<u8>, regras: Regras) -> Result<Self, Erro> {
        let invalido = |motivo: &str| Erro::TorrentInvalido(motivo.to_owned());
        let meta = librqbit::torrent_from_bytes(&bytes)
            .map_err(|erro| Erro::TorrentInvalido(erro.to_string()))?;
        let id = Id(meta.info_hash.0);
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
        info.validate()
            .map_err(|erro| Erro::TorrentInvalido(erro.to_string()))?;

        let previa = Previa {
            id,
            total: arquivos.iter().map(|arquivo| arquivo.tamanho).sum(),
            raiz: (!solto).then(|| nome.clone()),
            nome,
            arquivos,
        };
        Ok(Self { previa, bytes })
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Um magnet conferido.
pub struct Ima {
    pub id: Id,
    /// O que o magnet diz. Só vale até os metadados chegarem.
    pub nome: String,
    pub texto: String,
    pub tem_tracker: bool,
}

impl Ima {
    /// # Errors
    /// `TorrentInvalido` se não é um magnet com info hash v1.
    pub fn ler(texto: &str) -> Result<Self, Erro> {
        let texto = sem_escolha_de_arquivos(texto);
        let magnet =
            Magnet::parse(&texto).map_err(|erro| Erro::TorrentInvalido(format!("{erro:#}")))?;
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
            tem_tracker: !magnet.trackers.is_empty(),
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
/// Caminho que não dá para ler, tracker que não é `http`, `https` ou `udp`, e nome que o próprio Correnteza recusaria.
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
    let criado = librqbit::create_torrent(&caminho, opcoes, &BlockingSpawner::new(1))
        .await
        .map_err(do_motor)?;
    let bytes = criado.as_bytes().map_err(do_motor)?.to_vec();
    Ok(Torrent::ler(bytes, Regras::deste_sistema())?.bytes)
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

pub struct Sessao(Arc<Session>);

impl Sessao {
    pub async fn abrir(estado: &Path, pasta_padrao: PathBuf, rede: Rede) -> Result<Self, Erro> {
        let estado = pasta_da_librqbit(estado);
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
            client_name_and_version: Some(format!("Correnteza {}", env!("CARGO_PKG_VERSION"))),
            ..Default::default()
        };
        let sessao = Session::new_with_opts(pasta_padrao, opcoes)
            .await
            .map_err(do_motor)?;
        Ok(Self(sessao))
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
            .map(Punho)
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

/// Um torrent dentro da librqbit.
#[derive(Clone)]
pub struct Punho(Arc<ManagedTorrent>);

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
        }
    }
}

fn do_motor(erro: impl std::fmt::Display) -> Erro {
    // `{:#}` mostra a cadeia inteira de causas do anyhow.
    Erro::Motor(format!("{erro:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(ima.tem_tracker);
    }

    #[test]
    fn magnet_sem_nome_mostra_o_info_hash() {
        let ima = Ima::ler(&format!("magnet:?xt=urn:btih:{HASH}")).unwrap();
        assert_eq!((ima.nome.as_str(), ima.tem_tracker), (HASH, false));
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
