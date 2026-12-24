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
        #[arg(long, value_name = "N", value_parser = parse_limit)]
        down: Option<u32>,
        /// Por segundo, como 500K ou 2M. 0 tira o limite
        #[arg(long, value_name = "N", value_parser = parse_limit)]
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
    #[arg(long, value_name = "RATIO", value_parser = parse_ratio, conflicts_with = "stopped")]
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

fn parse_limit(text: &str) -> Result<u32, String> {
    u32::try_from(format::parse_bytes(text)?).map_err(|_| format!("\"{text}\" passa de 4 GiB/s"))
}

fn parse_ratio(text: &str) -> Result<f64, String> {
    text.replace(',', ".")
        .parse()
        .ok()
        .filter(|ratio: &f64| ratio.is_finite() && *ratio > 0.0)
        .ok_or_else(|| format!("\"{text}\" não é um número maior que zero"))
}

/// `println!` entra em pânico com o cano fechado (`| head`), e o motor não fecharia direito.
fn print_line(line: impl fmt::Display) {
    writeln!(std::io::stdout(), "{line}").ok();
}

#[tokio::main]
async fn main() -> ExitCode {
    // Desligado por padrão: o log da librqbit pode trazer a URL do tracker, que às vezes tem chave pessoal.
    let filter = EnvFilter::try_from_env("SEEDPACE_LOG").unwrap_or_else(|_| EnvFilter::new("off"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let Err(error) = run(&Cli::parse()).await else {
        return ExitCode::SUCCESS;
    };
    writeln!(std::io::stderr(), "seedpace: {error}").ok();
    match error {
        Error::StateInUse => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

async fn run(cli: &Cli) -> Result<(), Error> {
    match &cli.command {
        Command::Create(options) => return create(options).await,
        Command::Files { source } if !is_magnet(source) => {
            show_files(cli, &preview_file(Path::new(source))?);
            return Ok(());
        }
        _ => {}
    }
    let state = match &cli.state {
        Some(state) => state.clone(),
        None => default_state_dir()?,
    };
    if matches!(cli.command, Command::List) {
        return list(cli, &state);
    }
    if let Command::Download(options) = &cli.command
        && options.only.is_some()
        && options.sources.len() > 1
    {
        Cli::command()
            .error(ArgumentConflict, "--only vale para uma fonte só")
            .exit();
    }
    let engine = Engine::open(&state, cli.local_only.map(Network::local_only)).await?;
    let result = act(cli, &engine).await;
    let closed = engine.close().await;
    result.and(closed)
}

/// Os comandos que precisam do motor. Quem chama o fecha, com erro ou sem.
async fn act(cli: &Cli, engine: &Engine) -> Result<(), Error> {
    match &cli.command {
        Command::Files { source } => return magnet_files(cli, engine, source).await,
        Command::Download(options) => return download(cli, engine, options).await,
        Command::Run => return follow(cli, engine, None, None).await,
        Command::Pause { id } => engine.pause(find(engine, id)?).await?,
        Command::Resume { id } => engine.resume(find(engine, id)?).await?,
        Command::Verify { id } => verify(engine, find(engine, id)?).await?,
        Command::Remove { id, delete_files } => {
            engine.remove(find(engine, id)?, *delete_files).await?
        }
        Command::Queue { id, position } => {
            engine
                .move_in_queue(find(engine, id)?, position - 1)
                .await?;
        }
        Command::Limit { down, up } => {
            set_limits(cli, engine, *down, *up).await?;
        }
        Command::List | Command::Create(_) => {}
    }
    if cli.json {
        print_line(json!(*engine.snapshot()));
    }
    Ok(())
}

/// Aceita o começo do info hash, desde que só um torrent comece assim.
fn find(engine: &Engine, prefix: &str) -> Result<Id, Error> {
    let prefix = prefix.to_ascii_lowercase();
    let mut found = engine
        .snapshot()
        .torrents
        .iter()
        .map(|torrent| torrent.id)
        .filter(|id| !prefix.is_empty() && id.to_string().starts_with(&prefix))
        .collect::<Vec<_>>()
        .into_iter();
    match (found.next(), found.next()) {
        (Some(id), None) => Ok(id),
        (None, _) => Err(Error::Engine(format!(
            "nenhum torrent da lista começa com \"{prefix}\""
        ))),
        _ => Err(Error::Engine(format!(
            "mais de um torrent começa com \"{prefix}\"; escreva mais dígitos"
        ))),
    }
}

/// Espera a conferência: sair antes a deixaria para a próxima abertura.
async fn verify(engine: &Engine, id: Id) -> Result<(), Error> {
    engine.verify(id).await?;
    let mut snapshots = engine.subscribe();
    let finished = |snapshot: &std::sync::Arc<Snapshot>| {
        !snapshot
            .torrents
            .iter()
            .any(|torrent| torrent.id == id && torrent.state == State::Verifying)
    };
    tokio::select! {
        snapshot = snapshots.wait_for(finished) => match snapshot {
            Ok(snapshot) => failure_of(requested(&snapshot, Some(&[id]))),
            Err(_) => Ok(()),
        },
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

async fn set_limits(
    cli: &Cli,
    engine: &Engine,
    down: Option<u32>,
    up: Option<u32>,
) -> Result<(), Error> {
    let mut config = engine.snapshot().config.clone();
    if down.is_some() || up.is_some() {
        // Sem a opção, fica como está; com 0, sai o limite.
        let new =
            |request: Option<u32>, current| request.map_or(current, |n| Some(n).filter(|n| *n > 0));
        config = Config {
            down_limit: new(down, config.down_limit),
            up_limit: new(up, config.up_limit),
            ..config
        };
        engine.configure(config.clone()).await?;
    }
    if !cli.json {
        let text = |limit: Option<u32>| {
            limit.map_or_else(|| "sem limite".to_owned(), |n| format::rate(n.into()))
        };
        print_line(format_args!("descida: {}", text(config.down_limit)));
        print_line(format_args!("subida: {}", text(config.up_limit)));
    }
    Ok(())
}

async fn create(options: &Create) -> Result<(), Error> {
    let failure = |error| Error::Disk(format!("{}: {error}", options.output.display()));
    // Ler a origem pode levar minutos: melhor recusar antes.
    if options.output.exists() {
        return Err(failure(ErrorKind::AlreadyExists.into()));
    }
    let bytes = seedpace_engine::create(&options.path, options.trackers.clone(), None).await?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&options.output)
        .map_err(failure)?;
    if let Err(error) = file.write_all(&bytes) {
        std::fs::remove_file(&options.output).ok();
        return Err(failure(error));
    }
    print_line(options.output.display());
    Ok(())
}

fn list(cli: &Cli, state: &Path) -> Result<(), Error> {
    let snapshot = last_snapshot(state)?;
    let torrents = snapshot
        .as_ref()
        .map_or(&[][..], |snapshot| &snapshot.torrents);
    if cli.json {
        // Sem retrato gravado não há linha: inventar uma config vazia enganaria quem lê.
        if let Some(snapshot) = &snapshot {
            print_line(json!(snapshot));
        }
        return Ok(());
    }
    if torrents.is_empty() {
        print_line("nenhum torrent na lista");
    }
    for torrent in torrents {
        let ratio = format::ratio(torrent.uploaded, torrent.size);
        print_line(format_args!("{}  ratio {ratio}", line(torrent)));
    }
    Ok(())
}

fn line(torrent: &Summary) -> String {
    let id = torrent.id.to_string();
    let done = format::percent(torrent.downloaded, torrent.size);
    let error = torrent
        .error
        .as_deref()
        .map_or_else(String::new, |error| format!(": {error}"));
    format!(
        "{}  {done:>4}  {:<18}  {}{error}",
        &id[..8],
        torrent.state,
        torrent.name
    )
}

fn is_magnet(source: &str) -> bool {
    source.starts_with("magnet:")
}

fn show_files(cli: &Cli, preview: &Preview) {
    if cli.json {
        print_line(json!(preview));
        return;
    }
    print_line(format_args!(
        "{}  ({})",
        preview.name,
        format::bytes(preview.total)
    ));
    for file in &preview.files {
        print_line(format_args!(
            "{:>4}  {:>10}  {}",
            file.index,
            format::bytes(file.size),
            file.path.display()
        ));
    }
}

/// Buscar metadados põe o magnet na lista: quem só quer ver os arquivos sai como entrou.
async fn magnet_files(cli: &Cli, engine: &Engine, magnet: &str) -> Result<(), Error> {
    let before: Vec<Id> = engine.snapshot().torrents.iter().map(|t| t.id).collect();
    let preview = tokio::select! {
        preview = engine.preview(Source::Magnet(magnet.to_owned())) => Some(preview),
        _ = tokio::signal::ctrl_c() => None,
    };
    let added: Vec<Id> = engine
        .snapshot()
        .torrents
        .iter()
        .map(|t| t.id)
        .filter(|id| !before.contains(id))
        .collect();
    for id in added {
        engine.remove(id, false).await?;
    }
    if let Some(preview) = preview {
        show_files(cli, &preview?);
    }
    Ok(())
}

async fn download(cli: &Cli, engine: &Engine, options: &Download) -> Result<(), Error> {
    let dir = options
        .dir
        .clone()
        .unwrap_or_else(|| engine.snapshot().config.default_dir.clone());
    let mut ids = Vec::new();
    for source in &options.sources {
        let add_options = AddOptions {
            dir: dir.clone(),
            files: options.only.clone(),
            stopped: options.stopped,
            use_existing: options.use_existing,
            ..Default::default()
        };
        ids.push(add(engine, source, add_options).await?);
    }
    follow(cli, engine, Some(&ids), Some(options)).await
}

async fn add(engine: &Engine, source: &str, add_options: AddOptions) -> Result<Id, Error> {
    // O magnet guarda o pedido e volta na hora: ele vale mesmo se o processo morrer antes dos metadados.
    if is_magnet(source) {
        return engine.add_magnet(source.to_owned(), add_options).await;
    }
    let preview = engine.preview(Source::File(source.into())).await?;
    engine.add(preview.id, add_options).await?;
    Ok(preview.id)
}

/// Mostra o andamento até Ctrl-C ou até não haver mais o que esperar. Sem `ids`, é a lista toda.
async fn follow(
    cli: &Cli,
    engine: &Engine,
    ids: Option<&[Id]>,
    options: Option<&Download>,
) -> Result<(), Error> {
    let mut snapshots = engine.subscribe();
    let mut shown = HashMap::new();
    // Um só para o laço todo: um novo a cada volta perderia o Ctrl-C que chegasse entre duas.
    let mut interrupted = pin!(tokio::signal::ctrl_c());
    loop {
        let snapshot = snapshots.borrow_and_update().clone();
        show(cli, &snapshot, ids, &mut shown);
        if let Some(options) = options {
            if let Some(target) = options.until_ratio {
                pause_at_target(engine, &snapshot, ids, target).await?;
            }
            if finished(&snapshot, ids, options)? {
                return Ok(());
            }
        }
        tokio::select! {
            changed = snapshots.changed() => if changed.is_err() { return Ok(()) },
            _ = &mut interrupted => return Ok(()),
        }
    }
}

async fn pause_at_target(
    engine: &Engine,
    snapshot: &Snapshot,
    ids: Option<&[Id]>,
    target: f64,
) -> Result<(), Error> {
    for torrent in requested(snapshot, ids) {
        if torrent.state == State::Seeding && reached(torrent, target) {
            engine.pause(torrent.id).await?;
        }
    }
    Ok(())
}

fn reached(torrent: &Summary, ratio: f64) -> bool {
    torrent.uploaded as f64 >= ratio * torrent.size as f64
}

/// Em JSON, um retrato por linha. Em texto, uma linha por torrent quando o estado ou a porcentagem muda.
fn show(cli: &Cli, snapshot: &Snapshot, ids: Option<&[Id]>, shown: &mut HashMap<Id, String>) {
    if cli.json {
        print_line(json!(snapshot));
        return;
    }
    for torrent in requested(snapshot, ids) {
        let mark = line(torrent);
        if shown.get(&torrent.id) == Some(&mark) {
            continue;
        }
        let progress = match torrent.state {
            State::Downloading => format!(
                "  {}  {}",
                format::rate(torrent.down_rate),
                format::time_left(torrent.eta)
            ),
            _ => String::new(),
        };
        print_line(format_args!("{mark}{progress}"));
        shown.insert(torrent.id, mark);
    }
}

/// Verdadeiro quando o pedido não tem mais o que esperar.
///
/// # Errors
/// O motivo de quem ficou com erro, quando os outros já terminaram.
fn finished(snapshot: &Snapshot, ids: Option<&[Id]>, options: &Download) -> Result<bool, Error> {
    // A meta dos ajustes, se menor, para o torrent antes: esperar pela do pedido não acabaria.
    let target = options.until_ratio.map(|requested| {
        let saved = snapshot.config.ratio_target.map_or(requested, f64::from);
        requested.min(saved)
    });
    let waiting = |torrent: &Summary| match torrent.state {
        State::Failed => false,
        State::Seeding => target.is_some(),
        // "Concluído" também é o instante entre a conferência e a fila começar a semear.
        State::Completed => target.is_some_and(|target| !reached(torrent, target)),
        // Com `--stopped` não há download a esperar, e os metadados de um magnet podem nunca chegar.
        State::Stopped | State::FetchingMetadata => !options.stopped,
        _ => true,
    };
    if requested(snapshot, ids).any(waiting) {
        return Ok(false);
    }
    let all_failed = requested(snapshot, ids).all(|t| t.state == State::Failed);
    // Sem pedir para sair, continua semeando o que deu certo.
    if !all_failed && !options.exit_when_done && !options.stopped && options.until_ratio.is_none() {
        return Ok(false);
    }
    failure_of(requested(snapshot, ids)).map(|()| true)
}

fn failure_of<'a>(mut torrents: impl Iterator<Item = &'a Summary>) -> Result<(), Error> {
    match torrents.find(|torrent| torrent.state == State::Failed) {
        Some(torrent) => {
            let reason = torrent.error.as_deref().unwrap_or("sem detalhe");
            Err(Error::Engine(format!("{}: {reason}", torrent.name)))
        }
        None => Ok(()),
    }
}

fn requested<'a>(
    snapshot: &'a Snapshot,
    ids: Option<&'a [Id]>,
) -> impl Iterator<Item = &'a Summary> {
    snapshot
        .torrents
        .iter()
        .filter(move |torrent| ids.is_none_or(|ids| ids.contains(&torrent.id)))
}
