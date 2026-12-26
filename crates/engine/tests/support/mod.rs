//! Apoio dos testes e da demonstração: tracker HTTP, arquivos gerados e a trava das portas 4250 a 4259.
#![allow(dead_code, reason = "each test and the example use a part")]
#![allow(clippy::unwrap_used, clippy::expect_used, reason = "test code")]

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

use seedpace_core::{AddOptions, Error, Id, Network, Preview, Snapshot, Source, State, Summary};
use seedpace_engine::Engine;
use sha2::{Digest, Sha256};

pub const TRACKER_PORT: u16 = 4250;
pub const SEEDER_PORT: u16 = 4251;
pub const CLIENT_PORT: u16 = 4252;
pub const OUTSIDE_PORT: u16 = 4255;
pub const HOSTILE_PORT: u16 = 4259;
pub const DEADLINE: Duration = Duration::from_secs(60);

/// Pedaços pequenos para o mapa ter o que mostrar com poucos megabytes.
pub const PIECE: u32 = 64 << 10;

/// Tracker HTTP mínimo: guarda as portas anunciadas e responde sempre com 127.0.0.1.
pub struct Tracker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Tracker {
    /// Espera a porta 4250 ficar livre. Quem tem o tracker tem as portas do projeto:
    /// é a trava única entre testes, inclusive de processos diferentes.
    pub fn start() -> Self {
        let start = Instant::now();
        let listener = loop {
            match TcpListener::bind(("127.0.0.1", TRACKER_PORT)) {
                Ok(listener) => break listener,
                Err(error) if start.elapsed() > 5 * DEADLINE => {
                    panic!("port {TRACKER_PORT}: {error}")
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        let stop = Arc::new(AtomicBool::new(false));
        let thread = std::thread::spawn({
            let stop = stop.clone();
            move || serve(&listener, &stop)
        });
        Self {
            stop,
            thread: Some(thread),
        }
    }

    pub fn url() -> String {
        format!("http://127.0.0.1:{TRACKER_PORT}/announce")
    }
}

impl Drop for Tracker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Acorda o `accept` para a thread ver o aviso e soltar a porta.
        drop(TcpStream::connect(("127.0.0.1", TRACKER_PORT)));
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

fn serve(listener: &TcpListener, stop: &AtomicBool) {
    let mut peers: HashMap<String, Vec<u16>> = HashMap::new();
    for connection in listener.incoming() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let Ok(mut connection) = connection else {
            continue;
        };
        connection
            .set_read_timeout(Some(Duration::from_secs(2)))
            .ok();
        let mut request = [0; 4096];
        let received = connection.read(&mut request).unwrap_or(0);
        let request = String::from_utf8_lossy(&request[..received]);
        let query = request.split([' ', '?']).nth(2).unwrap_or_default();
        let field = |name: &str| {
            query
                .split('&')
                .filter_map(|pair| pair.split_once('='))
                .find(|(key, _)| *key == name)
                .map_or("", |(_, value)| value)
        };
        let ports = peers.entry(field("info_hash").to_lowercase()).or_default();
        if let Ok(port) = field("port").parse()
            && !ports.contains(&port)
        {
            ports.push(port);
        }
        let mut body = format!("d8:intervali1e5:peers{}:", ports.len() * 6).into_bytes();
        for port in ports {
            body.extend([127, 0, 0, 1]);
            body.extend(port.to_be_bytes());
        }
        body.push(b'e');
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        connection.write_all(header.as_bytes()).ok();
        connection.write_all(&body).ok();
    }
}

/// Tracker em 4259 que ataca quem pergunta: `/huge` manda 256 MiB, `/junk` manda 1 MiB de listas sem fim,
/// `/swarm` manda a cada pedido 170 mil endereços que ninguém viu, `/haste` pede para ser chamado de novo
/// já, `/redirect` manda procurar o tracker em `[::1]`, `/neighbor` entrega um par desta máquina e um de fora,
/// e o resto pinga bytes sem nunca terminar.
/// Só existe com o [`Tracker`] no ar, que é a trava das portas.
pub struct HostileTracker {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Um por conexão, quando quem perguntou desliga.
    pub attacks: mpsc::Receiver<Attack>,
    /// Pedidos já recebidos, respondidos ou não.
    pub requests: Arc<AtomicUsize>,
    hold: Arc<AtomicBool>,
}

#[derive(Debug)]
pub struct Attack {
    pub huge: bool,
    pub sent: usize,
    pub lasted: Duration,
}

impl HostileTracker {
    pub fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", HOSTILE_PORT)).unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let hold = Arc::new(AtomicBool::new(false));
        let requests = Arc::new(AtomicUsize::new(0));
        let (sender, attacks) = mpsc::channel();
        let thread = std::thread::spawn({
            let (stop, hold, requests) = (stop.clone(), hold.clone(), requests.clone());
            // Cada resposta do enxame traz endereços novos.
            let turn = Arc::new(AtomicUsize::new(0));
            move || {
                for connection in listener.incoming().flatten() {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let sender = sender.clone();
                    let (hold, requests, turn) = (hold.clone(), requests.clone(), turn.clone());
                    // Quem ouve pode já ter visto o que queria.
                    std::thread::spawn(move || {
                        sender
                            .send(attack(connection, &hold, &requests, &turn))
                            .ok()
                    });
                }
            }
        });
        Self {
            stop,
            thread: Some(thread),
            attacks,
            requests,
            hold,
        }
    }

    /// Daqui em diante os pedidos chegam e ficam sem resposta, até [`Self::release`].
    pub fn hold(&self) {
        self.hold.store(true, Ordering::Relaxed);
    }

    pub fn release(&self) {
        self.hold.store(false, Ordering::Relaxed);
    }

    pub fn url(route: &str) -> String {
        format!("http://127.0.0.1:{HOSTILE_PORT}/{route}")
    }
}

impl Drop for HostileTracker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        drop(TcpStream::connect(("127.0.0.1", HOSTILE_PORT)));
        if let Some(thread) = self.thread.take() {
            thread.join().ok();
        }
    }
}

fn attack(
    mut connection: TcpStream,
    hold: &AtomicBool,
    requests: &AtomicUsize,
    turn: &AtomicUsize,
) -> Attack {
    const HUGE: usize = 256 << 20;
    let mut request = [0; 4096];
    let received = connection.read(&mut request).unwrap_or(0);
    let request = &request[..received];
    requests.fetch_add(1, Ordering::Relaxed);
    while hold.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(20));
    }
    let start = Instant::now();
    let huge = request.starts_with(b"GET /huge");
    if request.starts_with(b"GET /redirect") {
        let redirect = format!(
            "HTTP/1.1 302 Found\r\nLocation: http://[::1]:{OUTSIDE_PORT}/redirect\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        connection.write_all(redirect.as_bytes()).ok();
        return Attack {
            huge,
            sent: 0,
            lasted: start.elapsed(),
        };
    }
    let whole = if request.starts_with(b"GET /junk") {
        Some(vec![b'l'; (1 << 20) - 1])
    } else if request.starts_with(b"GET /haste") {
        Some(b"d8:intervali0e5:peers0:e".to_vec())
    } else if request.starts_with(b"GET /neighbor") {
        // 192.0.2.0/24 é reservada para documentação: não é de ninguém.
        Some(b"d8:intervali1e5:peers12:\xc0\x00\x02\x01\x00\x09\x7f\x00\x00\x01\x00\x09e".to_vec())
    } else if request.starts_with(b"GET /swarm") {
        Some(swarm(turn.fetch_add(1, Ordering::Relaxed)))
    } else {
        None
    };
    let sent = if let Some(body) = whole {
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        connection.write_all(header.as_bytes()).ok();
        connection.write_all(&body).ok();
        body.len()
    } else {
        let (header, block, pause) = if huge {
            let header = format!("HTTP/1.1 200 OK\r\nContent-Length: {HUGE}\r\n\r\n");
            (header, vec![b'0'; 64 << 10], Duration::ZERO)
        } else {
            let header = "HTTP/1.1 200 OK\r\n\r\n".to_owned();
            (header, vec![b'0'], Duration::from_millis(200))
        };
        let mut sent = 0;
        let mut going = connection.write_all(header.as_bytes()).is_ok();
        while going && sent < HUGE {
            std::thread::sleep(pause);
            going = connection.write_all(&block).is_ok();
            sent += block.len();
        }
        sent
    };
    Attack {
        huge,
        sent,
        lasted: start.elapsed(),
    }
}

/// Resposta válida, pouco abaixo de 1 MiB, com 170 mil endereços de `127.0.0.0/8` que não se repetem
/// entre respostas. Nada sai desta máquina: a porta 4258 não tem ninguém, e `127.0.0.x` não é usado.
fn swarm(turn: usize) -> Vec<u8> {
    const PER_RESPONSE: usize = 170_000;
    let mut body = format!("d8:intervali1e5:peers{}:", PER_RESPONSE * 6).into_bytes();
    for i in 0..PER_RESPONSE {
        let n = 256 + (turn * PER_RESPONSE + i) % 0x00FF_0000;
        body.extend([127, (n >> 16) as u8, (n >> 8) as u8, n as u8]);
        body.extend(4258u16.to_be_bytes());
    }
    body.push(b'e');
    body
}

/// Roda o teste com o tracker no ar. O runtime morre antes do tracker, também em pânico,
/// então as portas dos clientes já estão livres quando o próximo teste entra.
pub fn with_network<Test: Future<Output = ()>>(test: impl FnOnce() -> Test) {
    let _tracker = Tracker::start();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(test());
}

/// O caminho já vem resolvido, como o motor o devolve: no Windows do GitHub, o `TEMP` usa o nome curto `RUNNER~1`.
pub fn temp_dir() -> tempfile::TempDir {
    let mac_dir = Path::new("/private/tmp");
    let base = if mac_dir.is_dir() {
        mac_dir.to_owned()
    } else {
        seedpace_engine::real_path(&std::env::temp_dir()).unwrap()
    };
    tempfile::Builder::new()
        .prefix("seedpace-")
        .tempdir_in(base)
        .unwrap()
}

/// Bytes pseudoaleatórios que dependem só da semente.
pub fn content(seed: u64, size: usize) -> Vec<u8> {
    let mut state = 0x9E37_79B9_7F4A_7C15 ^ seed;
    let mut bytes = Vec::with_capacity(size + 8);
    while bytes.len() < size {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend(state.to_le_bytes());
    }
    bytes.truncate(size);
    bytes
}

/// Cria `<dir>/<name>` com três arquivos, um deles em subpasta, e devolve o caminho.
pub fn generate_files(dir: &Path, name: &str, bytes_per_file: usize) -> PathBuf {
    let root = dir.join(name);
    std::fs::create_dir_all(root.join("dia 2")).unwrap();
    for (seed, file) in ["cachoeira.raw", "trilha.raw", "dia 2/mirante.raw"]
        .iter()
        .enumerate()
    {
        // Tamanhos quebrados: a divisa entre arquivos cai no meio de um pedaço.
        let size = bytes_per_file + 1000 * (seed + 1);
        std::fs::write(root.join(file), content(seed as u64 + 1, size)).unwrap();
    }
    root
}

/// SHA-256 de cada arquivo da pasta, com caminho relativo e em ordem.
pub fn hashes(root: &Path) -> Vec<(PathBuf, String)> {
    let mut list = Vec::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            list.push((path.strip_prefix(root).unwrap().to_owned(), sha256(&path)));
        }
    }
    list.sort();
    list
}

pub fn sha256(file: &Path) -> String {
    let summary = Sha256::digest(std::fs::read(file).unwrap());
    summary.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Cria `<output>` a partir de `root`, com o tracker de teste.
pub async fn make_torrent(root: &Path, output: &Path) {
    let bytes = seedpace_engine::create(root, vec![Tracker::url()], Some(PIECE))
        .await
        .unwrap();
    std::fs::write(output, bytes).unwrap();
}

/// Semeia em 4251 o que já está em `<dir>/<nome do torrent>`.
pub async fn start_seeder(state: &Path, torrent: &Path, dir: &Path) -> Engine {
    let engine = Engine::open(state, Some(Network::local_only(SEEDER_PORT)))
        .await
        .unwrap();
    let id = engine
        .preview(Source::File(torrent.to_owned()))
        .await
        .unwrap()
        .id;
    let add_options = AddOptions {
        dir: dir.to_owned(),
        use_existing: true,
        ..Default::default()
    };
    engine.add(id, add_options).await.unwrap();
    // Só "concluído" não basta: o torrent conferido ainda parado recusa a conexão, e a busca do magnet
    // tenta cada par uma vez só a cada 2 minutos.
    wait_for_state(&engine, id, State::Seeding).await;
    engine
}

/// Espera o retrato cumprir a condição; em 60 s desiste mostrando o último.
pub async fn wait_for(engine: &Engine, id: Id, what: &str, condition: impl Fn(&Snapshot) -> bool) {
    let mut snapshots = engine.subscribe();
    let arrived =
        tokio::time::timeout(DEADLINE, snapshots.wait_for(|snapshot| condition(snapshot))).await;
    if arrived.is_err() {
        panic!(
            "{id} did not reach {what}: {:#?}",
            engine.snapshot().torrents
        );
    }
}

/// Um `.torrent` de três arquivos, um cliente sem ninguém semeando e uma pasta de destino vazia.
pub struct Scenario {
    pub _temp: tempfile::TempDir,
    pub engine: Engine,
    pub state: PathBuf,
    pub torrent: PathBuf,
    pub origin: PathBuf,
    pub destination: PathBuf,
    pub preview: Preview,
}

pub async fn scenario() -> Scenario {
    scenario_with(100_000).await
}

pub async fn scenario_with(bytes_per_file: usize) -> Scenario {
    let temp = temp_dir();
    let root = temp.path();
    let origin = generate_files(&root.join("origin"), "fotos-da-serra", bytes_per_file);
    let torrent = root.join("fotos.torrent");
    make_torrent(&origin, &torrent).await;
    let destination = root.join("destination");
    std::fs::create_dir(&destination).unwrap();
    let state = root.join("state");
    let engine = open(&state).await;
    let preview = engine.preview(Source::File(torrent.clone())).await.unwrap();
    Scenario {
        _temp: temp,
        engine,
        state,
        torrent,
        origin,
        destination,
        preview,
    }
}

pub fn to_dir(dir: &Path) -> AddOptions {
    AddOptions {
        dir: dir.to_owned(),
        ..Default::default()
    }
}

/// Com a confirmação de que os arquivos que já estão lá são do torrent.
pub fn confirming(dir: &Path) -> AddOptions {
    AddOptions {
        use_existing: true,
        ..to_dir(dir)
    }
}

/// Abre o cliente de teste.
pub async fn open(state: &Path) -> Engine {
    try_open(state).await.unwrap()
}

pub async fn try_open(state: &Path) -> Result<Engine, Error> {
    Engine::open(state, Some(Network::local_only(CLIENT_PORT))).await
}

pub async fn wait_for_state(engine: &Engine, id: Id, state: State) {
    wait_for(engine, id, &state.to_string(), |snapshot| {
        snapshot
            .torrents
            .iter()
            .any(|torrent| torrent.id == id && torrent.state == state)
    })
    .await;
}

pub fn summary(engine: &Engine, id: Id) -> Summary {
    let snapshot = engine.snapshot();
    let torrent = snapshot.torrents.iter().find(|torrent| torrent.id == id);
    torrent.unwrap().clone()
}

/// Semeia só uma parte: falta um dos três arquivos. Devolve quantos bytes ele tem para dar.
pub async fn start_partial_seeder(root: &Path, torrent: &Path, origin: &Path) -> (Engine, u64) {
    let dir = root.join("part");
    copy_dir(origin, &dir.join(origin.file_name().unwrap()));
    std::fs::remove_file(dir.join("fotos-da-serra/trilha.raw")).unwrap();
    let network = Some(Network::local_only(SEEDER_PORT));
    let engine = Engine::open(&root.join("part-state"), network)
        .await
        .unwrap();
    let preview = engine
        .preview(Source::File(torrent.to_owned()))
        .await
        .unwrap();
    let add_options = AddOptions {
        use_existing: true,
        ..to_dir(&dir)
    };
    engine.add(preview.id, add_options).await.unwrap();
    wait_for_state(&engine, preview.id, State::Downloading).await;
    let has = summary(&engine, preview.id).downloaded;
    assert!(has > 0 && has < preview.total);
    (engine, has)
}

/// Copia a pasta inteira.
pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let new = to.join(path.file_name().unwrap());
        if path.is_dir() {
            copy_dir(&path, &new);
        } else {
            std::fs::copy(&path, &new).unwrap();
        }
    }
}

/// Tira a pasta do lugar com o app aberto. Vai arquivo por arquivo porque o Windows não renomeia
/// uma pasta que tem arquivo aberto dentro.
pub fn move_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let path = entry.unwrap().path();
        let new = to.join(path.file_name().unwrap());
        if path.is_dir() {
            move_dir(&path, &new);
        } else {
            std::fs::rename(&path, &new).unwrap();
        }
    }
    std::fs::remove_dir(from).unwrap();
}
