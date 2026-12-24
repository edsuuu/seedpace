//! Apoio dos testes e da demonstração: tracker HTTP, arquivos gerados e a trava das portas 4250 a 4259.
#![allow(dead_code, reason = "cada teste e o exemplo usam uma parte")]
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "código de teste")]

use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use correnteza_motor::Motor;
use correnteza_nucleo::{Adicao, Erro, Estado, Fonte, Id, Previa, Rede, Resumo, Retrato};
use sha2::{Digest, Sha256};

pub const PORTA_TRACKER: u16 = 4250;
pub const PORTA_SEMEADOR: u16 = 4251;
pub const PORTA_CLIENTE: u16 = 4252;
pub const PORTA_FORA: u16 = 4255;
pub const PORTA_HOSTIL: u16 = 4259;
pub const PRAZO: Duration = Duration::from_secs(60);

/// Pedaços pequenos para o mapa ter o que mostrar com poucos megabytes.
pub const PEDACO: u32 = 64 << 10;

/// Tracker HTTP mínimo: guarda as portas anunciadas e responde sempre com 127.0.0.1.
pub struct Tracker {
    parar: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Tracker {
    /// Espera a porta 4250 ficar livre. Quem tem o tracker tem as portas do projeto:
    /// é a trava única entre testes, inclusive de processos diferentes.
    pub fn iniciar() -> Self {
        let comeco = Instant::now();
        let escuta = loop {
            match TcpListener::bind(("127.0.0.1", PORTA_TRACKER)) {
                Ok(escuta) => break escuta,
                Err(erro) if comeco.elapsed() > 5 * PRAZO => {
                    panic!("porta {PORTA_TRACKER}: {erro}")
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        let parar = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let parar = parar.clone();
            move || atender(&escuta, &parar)
        });
        Self {
            parar,
            thread: Some(thread),
        }
    }

    pub fn url() -> String {
        format!("http://127.0.0.1:{PORTA_TRACKER}/announce")
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        // Acorda o `accept` para a thread ver o aviso e soltar a porta.
        drop(TcpStream::connect(("127.0.0.1", PORTA_TRACKER)));
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

fn atender(escuta: &TcpListener, parar: &AtomicBool) {
    let mut pares: HashMap<String, Vec<u16>> = HashMap::new();
    for conexao in escuta.incoming() {
        if parar.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut conexao) = conexao else { continue };
        conexao.set_read_timeout(Some(Duration::from_secs(2))).ok();
        let mut pedido = [0; 4096];
        let lidos = conexao.read(&mut pedido).unwrap_or(0);
        let pedido = String::from_utf8_lossy(&pedido[..lidos]);
        let consulta = pedido.split([' ', '?']).nth(2).unwrap_or_default();
        let campo = |nome: &str| {
            consulta
                .split('&')
                .filter_map(|par| par.split_once('='))
                .find(|(chave, _)| *chave == nome)
                .map_or("", |(_, valor)| valor)
        };
        let portas = pares.entry(campo("info_hash").to_lowercase()).or_default();
        if let Ok(porta) = campo("port").parse()
            && !portas.contains(&porta)
        {
            portas.push(porta);
        }
        let mut corpo = format!("d8:intervali1e5:peers{}:", portas.len() * 6).into_bytes();
        for porta in portas {
            corpo.extend([127, 0, 0, 1]);
            corpo.extend(porta.to_be_bytes());
        }
        corpo.push(b'e');
        let cabecalho = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            corpo.len()
        );
        conexao.write_all(cabecalho.as_bytes()).ok();
        conexao.write_all(&corpo).ok();
    }
}

/// Tracker em 4259 que ataca quem pergunta: `/gigante` manda 256 MiB, `/lixo` manda 1 MiB de listas sem fim,
/// `/enxame` manda a cada pedido 170 mil endereços que ninguém viu, `/pressa` pede para ser chamado de novo
/// já, `/desvio` manda procurar o tracker em `[::1]`, `/vizinho` entrega um par desta máquina e um de fora,
/// e o resto pinga bytes sem nunca terminar.
/// Só existe com o [`Tracker`] no ar, que é a trava das portas.
pub struct TrackerHostil {
    parar: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Um por conexão, quando quem perguntou desliga.
    pub ataques: mpsc::Receiver<Ataque>,
    /// Pedidos já recebidos, respondidos ou não.
    pub pedidos: Arc<AtomicUsize>,
    segurar: Arc<AtomicBool>,
}

#[derive(Debug)]
pub struct Ataque {
    pub gigante: bool,
    pub enviados: usize,
    pub durou: Duration,
}

impl TrackerHostil {
    pub fn iniciar() -> Self {
        let escuta = TcpListener::bind(("127.0.0.1", PORTA_HOSTIL)).unwrap();
        let parar = Arc::new(AtomicBool::new(false));
        let segurar = Arc::new(AtomicBool::new(false));
        let pedidos = Arc::new(AtomicUsize::new(0));
        let (aviso, ataques) = mpsc::channel();
        let thread = std::thread::spawn({
            let (parar, segurar, pedidos) = (parar.clone(), segurar.clone(), pedidos.clone());
            // Cada resposta do enxame traz endereços novos.
            let vez = Arc::new(AtomicUsize::new(0));
            move || {
                for conexao in escuta.incoming().flatten() {
                    if parar.load(Ordering::Relaxed) {
                        return;
                    }
                    let aviso = aviso.clone();
                    let (segurar, pedidos, vez) = (segurar.clone(), pedidos.clone(), vez.clone());
                    // Quem ouve pode já ter visto o que queria.
                    std::thread::spawn(move || {
                        aviso.send(atacar(conexao, &segurar, &pedidos, &vez)).ok()
                    });
                }
            }
        });
        Self {
            parar,
            thread: Some(thread),
            ataques,
            pedidos,
            segurar,
        }
    }

    /// Daqui em diante os pedidos chegam e ficam sem resposta, até [`Self::soltar`].
    pub fn segurar(&self) {
        self.segurar.store(true, Ordering::Relaxed);
    }

    pub fn soltar(&self) {
        self.segurar.store(false, Ordering::Relaxed);
    }

    pub fn url(rota: &str) -> String {
        format!("http://127.0.0.1:{PORTA_HOSTIL}/{rota}")
    }
}

impl Drop for TrackerHostil {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::Relaxed);
        drop(TcpStream::connect(("127.0.0.1", PORTA_HOSTIL)));
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

fn atacar(
    mut conexao: TcpStream,
    segurar: &AtomicBool,
    pedidos: &AtomicUsize,
    vez: &AtomicUsize,
) -> Ataque {
    const GIGANTE: usize = 256 << 20;
    let mut pedido = [0; 4096];
    let lidos = conexao.read(&mut pedido).unwrap_or(0);
    let pedido = &pedido[..lidos];
    pedidos.fetch_add(1, Ordering::Relaxed);
    while segurar.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let comeco = Instant::now();
    let gigante = pedido.starts_with(b"GET /gigante");
    if pedido.starts_with(b"GET /desvio") {
        let desvio = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://[::1]:{PORTA_FORA}/desvio\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        conexao.write_all(desvio.as_bytes()).ok();
        return Ataque {
            gigante,
            enviados: 0,
            durou: comeco.elapsed(),
        };
    }
    let inteiro = if pedido.starts_with(b"GET /lixo") {
        Some(vec![b'l'; (1 << 20) - 1])
    } else if pedido.starts_with(b"GET /pressa") {
        Some(b"d8:intervali0e5:peers0:e".to_vec())
    } else if pedido.starts_with(b"GET /vizinho") {
        // 192.0.2.0/24 é reservada para documentação: não é de ninguém.
        Some(b"d8:intervali1e5:peers12:\xc0\x00\x02\x01\x00\x09\x7f\x00\x00\x01\x00\x09e".to_vec())
    } else if pedido.starts_with(b"GET /enxame") {
        Some(enxame(vez.fetch_add(1, Ordering::Relaxed)))
    } else {
        None
    };
    let enviados = if let Some(corpo) = inteiro {
        let cabecalho = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            corpo.len()
        );
        conexao.write_all(cabecalho.as_bytes()).ok();
        conexao.write_all(&corpo).ok();
        corpo.len()
    } else {
        let (cabecalho, bloco, pausa) = if gigante {
            let cabecalho = format!("HTTP/1.1 200 OK\r\nContent-Length: {GIGANTE}\r\n\r\n");
            (cabecalho, vec![b'0'; 64 << 10], Duration::ZERO)
        } else {
            let cabecalho = "HTTP/1.1 200 OK\r\n\r\n".to_owned();
            (cabecalho, vec![b'0'], Duration::from_millis(200))
        };
        let mut enviados = 0;
        let mut continua = conexao.write_all(cabecalho.as_bytes()).is_ok();
        while continua && enviados < GIGANTE {
            std::thread::sleep(pausa);
            continua = conexao.write_all(&bloco).is_ok();
            enviados += bloco.len();
        }
        enviados
    };
    Ataque {
        gigante,
        enviados,
        durou: comeco.elapsed(),
    }
}

/// Resposta válida, pouco abaixo de 1 MiB, com 170 mil endereços de `127.0.0.0/8` que não se repetem
/// entre respostas. Nada sai desta máquina: a porta 4258 não tem ninguém, e `127.0.0.x` não é usado.
fn enxame(vez: usize) -> Vec<u8> {
    const POR_RESPOSTA: usize = 170_000;
    let mut corpo = format!("d8:intervali1e5:peers{}:", POR_RESPOSTA * 6).into_bytes();
    for i in 0..POR_RESPOSTA {
        let n = 256 + (vez * POR_RESPOSTA + i) % 0x00FF_0000;
        corpo.extend([127, (n >> 16) as u8, (n >> 8) as u8, n as u8]);
        corpo.extend(4258u16.to_be_bytes());
    }
    corpo.push(b'e');
    corpo
}

/// Roda o teste com o tracker no ar. O runtime morre antes do tracker, também em pânico,
/// então as portas dos clientes já estão livres quando o próximo teste entra.
pub fn com_rede<Teste: Future<Output = ()>>(teste: impl FnOnce() -> Teste) {
    let _tracker = Tracker::iniciar();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(teste());
}

pub fn pasta_temporaria() -> tempfile::TempDir {
    let do_mac = Path::new("/private/tmp");
    let base = if do_mac.is_dir() {
        do_mac.to_owned()
    } else {
        std::env::temp_dir()
    };
    tempfile::Builder::new()
        .prefix("correnteza-")
        .tempdir_in(base)
        .unwrap()
}

/// Bytes pseudoaleatórios que dependem só da semente.
pub fn conteudo(semente: u64, tamanho: usize) -> Vec<u8> {
    let mut estado = 0x9E37_79B9_7F4A_7C15 ^ semente;
    let mut bytes = Vec::with_capacity(tamanho + 8);
    while bytes.len() < tamanho {
        estado ^= estado << 13;
        estado ^= estado >> 7;
        estado ^= estado << 17;
        bytes.extend(estado.to_le_bytes());
    }
    bytes.truncate(tamanho);
    bytes
}

/// Cria `<pasta>/<nome>` com três arquivos, um deles em subpasta, e devolve o caminho.
pub fn gerar_arquivos(pasta: &Path, nome: &str, bytes_por_arquivo: usize) -> PathBuf {
    let raiz = pasta.join(nome);
    std::fs::create_dir_all(raiz.join("dia 2")).unwrap();
    for (semente, arquivo) in ["cachoeira.raw", "trilha.raw", "dia 2/mirante.raw"]
        .iter()
        .enumerate()
    {
        // Tamanhos quebrados: a divisa entre arquivos cai no meio de um pedaço.
        let tamanho = bytes_por_arquivo + 1000 * (semente + 1);
        std::fs::write(raiz.join(arquivo), conteudo(semente as u64 + 1, tamanho)).unwrap();
    }
    raiz
}

/// SHA-256 de cada arquivo da pasta, com caminho relativo e em ordem.
pub fn hashes(raiz: &Path) -> Vec<(PathBuf, String)> {
    let mut lista = Vec::new();
    let mut pastas = vec![raiz.to_owned()];
    while let Some(pasta) = pastas.pop() {
        for entrada in std::fs::read_dir(pasta).unwrap() {
            let caminho = entrada.unwrap().path();
            if caminho.is_dir() {
                pastas.push(caminho);
                continue;
            }
            lista.push((
                caminho.strip_prefix(raiz).unwrap().to_owned(),
                sha256(&caminho),
            ));
        }
    }
    lista.sort();
    lista
}

pub fn sha256(arquivo: &Path) -> String {
    let resumo = Sha256::digest(std::fs::read(arquivo).unwrap());
    resumo.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Cria `<saida>` a partir de `raiz`, com o tracker de teste.
pub async fn criar_torrent(raiz: &Path, saida: &Path) {
    let bytes = correnteza_motor::criar(raiz, vec![Tracker::url()], Some(PEDACO))
        .await
        .unwrap();
    std::fs::write(saida, bytes).unwrap();
}

/// Semeia em 4251 o que já está em `<pasta>/<nome do torrent>`.
pub async fn semear(estado: &Path, torrent: &Path, pasta: &Path) -> Motor {
    let motor = Motor::abrir(estado, Some(Rede::so_local(PORTA_SEMEADOR)))
        .await
        .unwrap();
    let id = motor
        .previa(Fonte::Arquivo(torrent.to_owned()))
        .await
        .unwrap()
        .id;
    let adicao = Adicao {
        pasta: pasta.to_owned(),
        usar_existentes: true,
        ..Default::default()
    };
    motor.adicionar(id, adicao).await.unwrap();
    esperar(&motor, id, "semear", |retrato| {
        retrato
            .torrents
            .iter()
            .any(|torrent| torrent.concluido_em.is_some())
    })
    .await;
    motor
}

/// Espera o retrato cumprir a condição; em 60 s desiste mostrando o último.
pub async fn esperar(motor: &Motor, id: Id, o_que: &str, condicao: impl Fn(&Retrato) -> bool) {
    let mut retratos = motor.assinar();
    let chegou = tokio::time::timeout(PRAZO, retratos.wait_for(|retrato| condicao(retrato))).await;
    if chegou.is_err() {
        panic!("{id} não chegou a {o_que}: {:#?}", motor.retrato().torrents);
    }
}

/// Um `.torrent` de três arquivos, um cliente sem ninguém semeando e uma pasta de destino vazia.
pub struct Cenario {
    pub _temporaria: tempfile::TempDir,
    pub motor: Motor,
    pub estado: PathBuf,
    pub torrent: PathBuf,
    pub origem: PathBuf,
    pub destino: PathBuf,
    pub previa: Previa,
}

pub async fn cenario() -> Cenario {
    cenario_de(100_000).await
}

pub async fn cenario_de(bytes_por_arquivo: usize) -> Cenario {
    let temporaria = pasta_temporaria();
    let raiz = temporaria.path();
    let origem = gerar_arquivos(&raiz.join("origem"), "fotos-da-serra", bytes_por_arquivo);
    let torrent = raiz.join("fotos.torrent");
    criar_torrent(&origem, &torrent).await;
    let destino = raiz.join("destino");
    std::fs::create_dir(&destino).unwrap();
    let estado = raiz.join("estado");
    let motor = abrir(&estado).await;
    let previa = motor.previa(Fonte::Arquivo(torrent.clone())).await.unwrap();
    Cenario {
        _temporaria: temporaria,
        motor,
        estado,
        torrent,
        origem,
        destino,
        previa,
    }
}

pub fn em(pasta: &Path) -> Adicao {
    Adicao {
        pasta: pasta.to_owned(),
        ..Default::default()
    }
}

/// Com a confirmação de que os arquivos que já estão lá são do torrent.
pub fn confirmando(pasta: &Path) -> Adicao {
    Adicao {
        usar_existentes: true,
        ..em(pasta)
    }
}

/// Abre o cliente de teste.
pub async fn abrir(estado: &Path) -> Motor {
    tentar_abrir(estado).await.unwrap()
}

pub async fn tentar_abrir(estado: &Path) -> Result<Motor, Erro> {
    Motor::abrir(estado, Some(Rede::so_local(PORTA_CLIENTE))).await
}

pub async fn esperar_estado(motor: &Motor, id: Id, estado: Estado) {
    esperar(motor, id, &estado.to_string(), |retrato| {
        retrato
            .torrents
            .iter()
            .any(|torrent| torrent.id == id && torrent.estado == estado)
    })
    .await;
}

pub fn resumo(motor: &Motor, id: Id) -> Resumo {
    let retrato = motor.retrato();
    let torrent = retrato.torrents.iter().find(|torrent| torrent.id == id);
    torrent.unwrap().clone()
}

/// Semeia só uma parte: falta um dos três arquivos. Devolve quantos bytes ele tem para dar.
pub async fn semear_parte(raiz: &Path, torrent: &Path, origem: &Path) -> (Motor, u64) {
    let pasta = raiz.join("parte");
    copiar(origem, &pasta.join(origem.file_name().unwrap()));
    std::fs::remove_file(pasta.join("fotos-da-serra/trilha.raw")).unwrap();
    let rede = Some(Rede::so_local(PORTA_SEMEADOR));
    let motor = Motor::abrir(&raiz.join("estado-da-parte"), rede)
        .await
        .unwrap();
    let previa = motor
        .previa(Fonte::Arquivo(torrent.to_owned()))
        .await
        .unwrap();
    let adicao = Adicao {
        usar_existentes: true,
        ..em(&pasta)
    };
    motor.adicionar(previa.id, adicao).await.unwrap();
    esperar_estado(&motor, previa.id, Estado::Baixando).await;
    let tem = resumo(&motor, previa.id).baixado;
    assert!(tem > 0 && tem < previa.total);
    (motor, tem)
}

/// Copia a pasta inteira.
pub fn copiar(de: &Path, para: &Path) {
    std::fs::create_dir_all(para).unwrap();
    for entrada in std::fs::read_dir(de).unwrap() {
        let caminho = entrada.unwrap().path();
        let novo = para.join(caminho.file_name().unwrap());
        if caminho.is_dir() {
            copiar(&caminho, &novo);
        } else {
            std::fs::copy(&caminho, &novo).unwrap();
        }
    }
}
