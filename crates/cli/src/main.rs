use std::{
    collections::HashMap,
    fmt,
    fs::OpenOptions,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    pin::pin,
    process::ExitCode,
};

use clap::{Args, CommandFactory, Parser, Subcommand, error::ErrorKind::ArgumentConflict};
use seedpace_core::{
    AddOptions, Config, Error, Id, Network, Preview, Snapshot, Source, State, Summary, format,
};
use seedpace_engine::{Engine, default_state_dir, last_snapshot, preview_file};
use serde_json::json;
use tracing_subscriber::EnvFilter;

/// Baixa e semeia torrents.
#[derive(Parser)]
#[command(name = "seedpace", version)]
struct Cli {
    /// Pasta onde o Seedpace guarda a lista de torrents
    #[arg(long, global = true, value_name = "DIR")]
    state: Option<PathBuf>,
    /// Usa só 127.0.0.1 nesta porta, sem DHT, LSD nem UPnP
    #[arg(long, global = true, value_name = "PORT")]
    local_only: Option<u16>,
    /// Responde em JSON, um objeto por linha
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Mostra os arquivos de um .torrent ou de um magnet, com o índice de cada um
    Files { source: String },
    /// Adiciona torrents e mostra o progresso
    Download(Download),
    /// Baixa e semeia o que está na lista, até Ctrl-C
    Run,
    /// Mostra a lista como foi gravada pela última vez, mesmo com o Seedpace aberto
    List,
    /// Pausa um torrent
    Pause { id: String },
    /// Retoma um torrent ou tenta de novo o que está com erro
    Resume { id: String },
    /// Confere de novo cada pedaço no disco
    Verify { id: String },
    /// Tira um torrent da lista
    Remove {
        id: String,
        /// Apaga também os arquivos do torrent
        #[arg(long)]
        delete_files: bool,
    },
    /// Muda o lugar de um torrent na fila
    Queue {
        id: String,
        /// 1 é o topo
        #[arg(value_parser = clap::value_parser!(u32).range(1..))]
        position: u32,
    },
    /// Mostra ou muda os limites de velocidade de todos os torrents
    Limit {
        /// Por segundo, como 500K ou 2M. 0 tira o limite
        #[arg(long, value_name = "N", value_parser = ler_limite)]
        down: Option<u32>,
        /// Por segundo, como 500K ou 2M. 0 tira o limite
        #[arg(long, value_name = "N", value_parser = ler_limite)]
        up: Option<u32>,
    },
    /// Cria um .torrent a partir de um arquivo ou de uma pasta
    Create(Create),
}

#[derive(Args)]
struct Download {
    /// Arquivos .torrent ou magnets
    #[arg(required = true, value_name = "SOURCE")]
    sources: Vec<String>,
    /// Onde salvar [padrão: a pasta de downloads]
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Índices dos arquivos a baixar, separados por vírgula. Vale para uma fonte só
    #[arg(long, value_delimiter = ',', value_name = "INDEXES")]
    only: Option<Vec<usize>>,
    /// Adiciona parado e sai
    #[arg(long)]
    stopped: bool,
    /// Usa os arquivos que já estão no destino, depois de conferir cada pedaço
    #[arg(long)]
    use_existing: bool,
    /// Pausa cada um ao enviar esta proporção do tamanho, como 1.5, e então sai
    #[arg(long, value_name = "RATIO", value_parser = ler_ratio, conflicts_with = "stopped")]
    until_ratio: Option<f64>,
    /// Termina quando tudo concluir, sem ficar semeando
    #[arg(long)]
    exit_when_done: bool,
}

#[derive(Args)]
struct Create {
    /// Arquivo ou pasta de origem
    path: PathBuf,
    /// Endereço do tracker. Pode repetir
    #[arg(long = "tracker", value_name = "URL")]
    trackers: Vec<String>,
    /// Arquivo .torrent a criar. Não substitui um que já existe
    #[arg(short = 'o', long)]
    output: PathBuf,
}

fn ler_limite(texto: &str) -> Result<u32, String> {
    u32::try_from(format::parse_bytes(texto)?).map_err(|_| format!("\"{texto}\" passa de 4 GiB/s"))
}

fn ler_ratio(texto: &str) -> Result<f64, String> {
    texto
        .replace(',', ".")
        .parse()
        .ok()
        .filter(|ratio: &f64| ratio.is_finite() && *ratio > 0.0)
        .ok_or_else(|| format!("\"{texto}\" não é um número maior que zero"))
}

/// `println!` entra em pânico com o cano fechado (`| head`), e o motor não fecharia direito.
fn escrever(linha: impl fmt::Display) {
    writeln!(std::io::stdout(), "{linha}").ok();
}

#[tokio::main]
async fn main() -> ExitCode {
    // Desligado por padrão: o log da librqbit pode trazer a URL do tracker, que às vezes tem chave pessoal.
    let filtro = EnvFilter::try_from_env("SEEDPACE_LOG").unwrap_or_else(|_| EnvFilter::new("off"));
    tracing_subscriber::fmt()
        .with_env_filter(filtro)
        .with_writer(std::io::stderr)
        .init();

    let Err(error) = executar(&Cli::parse()).await else {
        return ExitCode::SUCCESS;
    };
    writeln!(std::io::stderr(), "seedpace: {error}").ok();
    match error {
        Error::StateInUse => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

async fn executar(cli: &Cli) -> Result<(), Error> {
    match &cli.command {
        Command::Create(opcoes) => return create(opcoes).await,
        Command::Files { source } if !e_magnet(source) => {
            mostrar_arquivos(cli, &preview_file(Path::new(source))?);
            return Ok(());
        }
        _ => {}
    }
    let state = match &cli.state {
        Some(state) => state.clone(),
        None => default_state_dir()?,
    };
    if matches!(cli.command, Command::List) {
        return lista(cli, &state);
    }
    if let Command::Download(opcoes) = &cli.command
        && opcoes.only.is_some()
        && opcoes.sources.len() > 1
    {
        Cli::command()
            .error(ArgumentConflict, "--only vale para uma fonte só")
            .exit();
    }
    let motor = Engine::open(&state, cli.local_only.map(Network::local_only)).await?;
    let resultado = agir(cli, &motor).await;
    let fechado = motor.close().await;
    resultado.and(fechado)
}

/// Os comandos que precisam do motor. Quem chama o fecha, com erro ou sem.
async fn agir(cli: &Cli, motor: &Engine) -> Result<(), Error> {
    match &cli.command {
        Command::Files { source } => return arquivos_do_magnet(cli, motor, source).await,
        Command::Download(opcoes) => return baixar(cli, motor, opcoes).await,
        Command::Run => return acompanhar(cli, motor, None, None).await,
        Command::Pause { id } => motor.pause(achar(motor, id)?).await?,
        Command::Resume { id } => motor.resume(achar(motor, id)?).await?,
        Command::Verify { id } => verify(motor, achar(motor, id)?).await?,
        Command::Remove { id, delete_files } => {
            motor.remove(achar(motor, id)?, *delete_files).await?
        }
        Command::Queue { id, position } => {
            motor.move_in_queue(achar(motor, id)?, position - 1).await?;
        }
        Command::Limit { down, up } => {
            limitar(cli, motor, *down, *up).await?;
        }
        Command::List | Command::Create(_) => {}
    }
    if cli.json {
        escrever(json!(*motor.snapshot()));
    }
    Ok(())
}

/// Aceita o começo do info hash, desde que só um torrent comece assim.
fn achar(motor: &Engine, prefixo: &str) -> Result<Id, Error> {
    let prefixo = prefixo.to_ascii_lowercase();
    let mut achados = motor
        .snapshot()
        .torrents
        .iter()
        .map(|torrent| torrent.id)
        .filter(|id| !prefixo.is_empty() && id.to_string().starts_with(&prefixo))
        .collect::<Vec<_>>()
        .into_iter();
    match (achados.next(), achados.next()) {
        (Some(id), None) => Ok(id),
        (None, _) => Err(Error::Engine(format!(
            "nenhum torrent da lista começa com \"{prefixo}\""
        ))),
        _ => Err(Error::Engine(format!(
            "mais de um torrent começa com \"{prefixo}\"; escreva mais dígitos"
        ))),
    }
}

/// Espera a conferência: sair antes a deixaria para a próxima abertura.
async fn verify(motor: &Engine, id: Id) -> Result<(), Error> {
    motor.verify(id).await?;
    let mut retratos = motor.subscribe();
    let terminou = |snapshot: &std::sync::Arc<Snapshot>| {
        !snapshot
            .torrents
            .iter()
            .any(|torrent| torrent.id == id && torrent.state == State::Verifying)
    };
    tokio::select! {
        snapshot = retratos.wait_for(terminou) => match snapshot {
            Ok(snapshot) => falha_de(pedidos(&snapshot, Some(&[id]))),
            Err(_) => Ok(()),
        },
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

async fn limitar(
    cli: &Cli,
    motor: &Engine,
    down: Option<u32>,
    up: Option<u32>,
) -> Result<(), Error> {
    let mut config = motor.snapshot().config.clone();
    if down.is_some() || up.is_some() {
        // Sem a opção, fica como está; com 0, sai o limite.
        let novo =
            |pedido: Option<u32>, atual| pedido.map_or(atual, |n| Some(n).filter(|n| *n > 0));
        config = Config {
            down_limit: novo(down, config.down_limit),
            up_limit: novo(up, config.up_limit),
            ..config
        };
        motor.configure(config.clone()).await?;
    }
    if !cli.json {
        let texto = |limite: Option<u32>| {
            limite.map_or_else(|| "sem limite".to_owned(), |n| format::rate(n.into()))
        };
        escrever(format_args!("descida: {}", texto(config.down_limit)));
        escrever(format_args!("subida: {}", texto(config.up_limit)));
    }
    Ok(())
}

async fn create(opcoes: &Create) -> Result<(), Error> {
    let falha = |error| Error::Disk(format!("{}: {error}", opcoes.output.display()));
    // Ler a origem pode levar minutos: melhor recusar antes.
    if opcoes.output.exists() {
        return Err(falha(ErrorKind::AlreadyExists.into()));
    }
    let bytes = seedpace_engine::create(&opcoes.path, opcoes.trackers.clone(), None).await?;
    let mut arquivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&opcoes.output)
        .map_err(falha)?;
    if let Err(error) = arquivo.write_all(&bytes) {
        std::fs::remove_file(&opcoes.output).ok();
        return Err(falha(error));
    }
    escrever(opcoes.output.display());
    Ok(())
}

fn lista(cli: &Cli, state: &Path) -> Result<(), Error> {
    let snapshot = last_snapshot(state)?;
    let torrents = snapshot.as_ref().map_or(&[][..], |r| &r.torrents);
    if cli.json {
        // Sem retrato gravado não há linha: inventar uma config vazia enganaria quem lê.
        if let Some(snapshot) = &snapshot {
            escrever(json!(snapshot));
        }
        return Ok(());
    }
    if torrents.is_empty() {
        escrever("nenhum torrent na lista");
    }
    for torrent in torrents {
        let ratio = format::ratio(torrent.uploaded, torrent.size);
        escrever(format_args!("{}  ratio {ratio}", linha(torrent)));
    }
    Ok(())
}

fn linha(torrent: &Summary) -> String {
    let id = torrent.id.to_string();
    let feito = format::percent(torrent.downloaded, torrent.size);
    let error = torrent
        .error
        .as_deref()
        .map_or_else(String::new, |error| format!(": {error}"));
    format!(
        "{}  {feito:>4}  {:<18}  {}{error}",
        &id[..8],
        torrent.state,
        torrent.name
    )
}

fn e_magnet(fonte: &str) -> bool {
    fonte.starts_with("magnet:")
}

fn mostrar_arquivos(cli: &Cli, preview: &Preview) {
    if cli.json {
        escrever(json!(preview));
        return;
    }
    escrever(format_args!(
        "{}  ({})",
        preview.name,
        format::bytes(preview.total)
    ));
    for arquivo in &preview.files {
        escrever(format_args!(
            "{:>4}  {:>10}  {}",
            arquivo.index,
            format::bytes(arquivo.size),
            arquivo.path.display()
        ));
    }
}

/// Buscar metadados põe o magnet na lista: quem só quer ver os arquivos sai como entrou.
async fn arquivos_do_magnet(cli: &Cli, motor: &Engine, magnet: &str) -> Result<(), Error> {
    let antes: Vec<Id> = motor.snapshot().torrents.iter().map(|t| t.id).collect();
    let preview = tokio::select! {
        preview = motor.preview(Source::Magnet(magnet.to_owned())) => Some(preview),
        _ = tokio::signal::ctrl_c() => None,
    };
    let novos: Vec<Id> = motor
        .snapshot()
        .torrents
        .iter()
        .map(|t| t.id)
        .filter(|id| !antes.contains(id))
        .collect();
    for id in novos {
        motor.remove(id, false).await?;
    }
    if let Some(preview) = preview {
        mostrar_arquivos(cli, &preview?);
    }
    Ok(())
}

async fn baixar(cli: &Cli, motor: &Engine, opcoes: &Download) -> Result<(), Error> {
    let dir = opcoes
        .dir
        .clone()
        .unwrap_or_else(|| motor.snapshot().config.default_dir.clone());
    let mut ids = Vec::new();
    for fonte in &opcoes.sources {
        let adicao = AddOptions {
            dir: dir.clone(),
            files: opcoes.only.clone(),
            stopped: opcoes.stopped,
            use_existing: opcoes.use_existing,
            ..Default::default()
        };
        ids.push(add(motor, fonte, adicao).await?);
    }
    acompanhar(cli, motor, Some(&ids), Some(opcoes)).await
}

async fn add(motor: &Engine, fonte: &str, adicao: AddOptions) -> Result<Id, Error> {
    // O magnet guarda o pedido e volta na hora: ele vale mesmo se o processo morrer antes dos metadados.
    if e_magnet(fonte) {
        return motor.add_magnet(fonte.to_owned(), adicao).await;
    }
    let preview = motor.preview(Source::File(fonte.into())).await?;
    motor.add(preview.id, adicao).await?;
    Ok(preview.id)
}

/// Mostra o andamento até Ctrl-C ou até não haver mais o que esperar. Sem `ids`, é a lista toda.
async fn acompanhar(
    cli: &Cli,
    motor: &Engine,
    ids: Option<&[Id]>,
    opcoes: Option<&Download>,
) -> Result<(), Error> {
    let mut retratos = motor.subscribe();
    let mut mostrados = HashMap::new();
    // Um só para o laço todo: um novo a cada volta perderia o Ctrl-C que chegasse entre duas.
    let mut interrompido = pin!(tokio::signal::ctrl_c());
    loop {
        let snapshot = retratos.borrow_and_update().clone();
        mostrar(cli, &snapshot, ids, &mut mostrados);
        if let Some(opcoes) = opcoes {
            if let Some(alvo) = opcoes.until_ratio {
                pausar_na_meta(motor, &snapshot, ids, alvo).await?;
            }
            if acabou(&snapshot, ids, opcoes)? {
                return Ok(());
            }
        }
        tokio::select! {
            mudou = retratos.changed() => if mudou.is_err() { return Ok(()) },
            _ = &mut interrompido => return Ok(()),
        }
    }
}

async fn pausar_na_meta(
    motor: &Engine,
    snapshot: &Snapshot,
    ids: Option<&[Id]>,
    alvo: f64,
) -> Result<(), Error> {
    for torrent in pedidos(snapshot, ids) {
        if torrent.state == State::Seeding && atingiu(torrent, alvo) {
            motor.pause(torrent.id).await?;
        }
    }
    Ok(())
}

fn atingiu(torrent: &Summary, ratio: f64) -> bool {
    torrent.uploaded as f64 >= ratio * torrent.size as f64
}

/// Em JSON, um retrato por linha. Em texto, uma linha por torrent quando o estado ou a porcentagem muda.
fn mostrar(
    cli: &Cli,
    snapshot: &Snapshot,
    ids: Option<&[Id]>,
    mostrados: &mut HashMap<Id, String>,
) {
    if cli.json {
        escrever(json!(snapshot));
        return;
    }
    for torrent in pedidos(snapshot, ids) {
        let marca = linha(torrent);
        if mostrados.get(&torrent.id) == Some(&marca) {
            continue;
        }
        let andamento = match torrent.state {
            State::Downloading => format!(
                "  {}  {}",
                format::rate(torrent.down_rate),
                format::time_left(torrent.eta)
            ),
            _ => String::new(),
        };
        escrever(format_args!("{marca}{andamento}"));
        mostrados.insert(torrent.id, marca);
    }
}

/// Verdadeiro quando o pedido não tem mais o que esperar.
///
/// # Errors
/// O motivo de quem ficou com erro, quando os outros já terminaram.
fn acabou(snapshot: &Snapshot, ids: Option<&[Id]>, opcoes: &Download) -> Result<bool, Error> {
    // A meta dos ajustes, se menor, para o torrent antes: esperar pela do pedido não acabaria.
    let meta = opcoes.until_ratio.map(|pedida| {
        let guardada = snapshot.config.ratio_target.map_or(pedida, f64::from);
        pedida.min(guardada)
    });
    let esperando = |torrent: &Summary| match torrent.state {
        State::Failed => false,
        State::Seeding => meta.is_some(),
        // "Concluído" também é o instante entre a conferência e a fila começar a semear.
        State::Completed => meta.is_some_and(|meta| !atingiu(torrent, meta)),
        // Com `--stopped` não há download a esperar, e os metadados de um magnet podem nunca chegar.
        State::Stopped | State::FetchingMetadata => !opcoes.stopped,
        _ => true,
    };
    if pedidos(snapshot, ids).any(esperando) {
        return Ok(false);
    }
    let tudo_com_erro = pedidos(snapshot, ids).all(|t| t.state == State::Failed);
    // Sem pedir para sair, continua semeando o que deu certo.
    if !tudo_com_erro && !opcoes.exit_when_done && !opcoes.stopped && opcoes.until_ratio.is_none() {
        return Ok(false);
    }
    falha_de(pedidos(snapshot, ids)).map(|()| true)
}

fn falha_de<'a>(mut torrents: impl Iterator<Item = &'a Summary>) -> Result<(), Error> {
    match torrents.find(|torrent| torrent.state == State::Failed) {
        Some(torrent) => {
            let reason = torrent.error.as_deref().unwrap_or("sem detalhe");
            Err(Error::Engine(format!("{}: {reason}", torrent.name)))
        }
        None => Ok(()),
    }
}

fn pedidos<'a>(snapshot: &'a Snapshot, ids: Option<&'a [Id]>) -> impl Iterator<Item = &'a Summary> {
    snapshot
        .torrents
        .iter()
        .filter(move |torrent| ids.is_none_or(|ids| ids.contains(&torrent.id)))
}
