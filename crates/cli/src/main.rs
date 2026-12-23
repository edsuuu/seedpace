use std::{
    fs::OpenOptions,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

use clap::{Args, Parser, Subcommand};
use correnteza_motor::{Motor, pasta_estado_padrao};
use correnteza_nucleo::{Adicao, Erro, Estado, Fonte, Id, Rede, Resumo, Retrato, formato};
use tracing_subscriber::EnvFilter;

/// Baixa e semeia torrents.
#[derive(Parser)]
#[command(name = "correnteza", version)]
struct Cli {
    /// Pasta onde o Correnteza guarda a lista de torrents
    #[arg(long, global = true, value_name = "PASTA")]
    estado: Option<PathBuf>,
    /// Usa só 127.0.0.1 nesta porta, sem DHT, LSD nem UPnP
    #[arg(long, global = true, value_name = "PORTA")]
    so_local: Option<u16>,
    #[command(subcommand)]
    comando: Comando,
}

#[derive(Subcommand)]
enum Comando {
    /// Adiciona torrents e mostra o progresso
    Baixar(Baixar),
    /// Cria um .torrent a partir de um arquivo ou de uma pasta
    Criar(Criar),
}

#[derive(Args)]
struct Baixar {
    /// Arquivos .torrent
    #[arg(required = true, value_name = "FONTE")]
    fontes: Vec<PathBuf>,
    /// Onde salvar [padrão: a pasta de downloads]
    #[arg(long)]
    pasta: Option<PathBuf>,
    /// Índices dos arquivos a baixar, separados por vírgula. Vale para uma fonte só
    #[arg(long, value_delimiter = ',', value_name = "ÍNDICES")]
    so: Option<Vec<usize>>,
    /// Usa os arquivos que já estão no destino, depois de conferir cada pedaço
    #[arg(long)]
    usar_existentes: bool,
    /// Termina quando tudo concluir, sem ficar semeando
    #[arg(long)]
    sair_ao_concluir: bool,
}

#[derive(Args)]
struct Criar {
    /// Arquivo ou pasta de origem
    caminho: PathBuf,
    /// Endereço do tracker. Pode repetir
    #[arg(long = "tracker", value_name = "URL")]
    trackers: Vec<String>,
    /// Arquivo .torrent a criar. Não substitui um que já existe
    #[arg(short = 'o', long)]
    saida: PathBuf,
}

#[tokio::main]
async fn main() -> ExitCode {
    // Desligado por padrão: o log da librqbit pode trazer a URL do tracker, que às vezes tem chave pessoal.
    let filtro =
        EnvFilter::try_from_env("CORRENTEZA_LOG").unwrap_or_else(|_| EnvFilter::new("off"));
    tracing_subscriber::fmt()
        .with_env_filter(filtro)
        .with_writer(std::io::stderr)
        .init();

    let cli = Cli::parse();
    let resultado = match &cli.comando {
        Comando::Baixar(opcoes) => baixar(&cli, opcoes).await,
        Comando::Criar(opcoes) => criar(opcoes).await,
    };
    let Err(erro) = resultado else {
        return ExitCode::SUCCESS;
    };
    eprintln!("correnteza: {erro}");
    match erro {
        Erro::EstadoEmUso => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

async fn criar(opcoes: &Criar) -> Result<(), Erro> {
    let falha = |erro| Erro::Disco(format!("{}: {erro}", opcoes.saida.display()));
    // Ler a origem pode levar minutos: melhor recusar antes.
    if opcoes.saida.exists() {
        return Err(falha(ErrorKind::AlreadyExists.into()));
    }
    let bytes = correnteza_motor::criar(&opcoes.caminho, opcoes.trackers.clone(), None).await?;
    let mut arquivo = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&opcoes.saida)
        .map_err(falha)?;
    if let Err(erro) = arquivo.write_all(&bytes) {
        std::fs::remove_file(&opcoes.saida).ok();
        return Err(falha(erro));
    }
    println!("{}", opcoes.saida.display());
    Ok(())
}

async fn baixar(cli: &Cli, opcoes: &Baixar) -> Result<(), Erro> {
    if opcoes.so.is_some() && opcoes.fontes.len() > 1 {
        return Err(Erro::Motor("--so vale para uma fonte só".to_owned()));
    }
    let estado = match &cli.estado {
        Some(estado) => estado.clone(),
        None => pasta_estado_padrao()?,
    };
    let motor = Motor::abrir(&estado, cli.so_local.map(Rede::so_local)).await?;
    let resultado = adicionar_e_acompanhar(&motor, opcoes).await;
    motor.fechar().await?;
    resultado
}

async fn adicionar_e_acompanhar(motor: &Motor, opcoes: &Baixar) -> Result<(), Erro> {
    let pasta = opcoes
        .pasta
        .clone()
        .unwrap_or_else(|| motor.retrato().config.pasta_padrao.clone());
    let mut ids = Vec::new();
    for fonte in &opcoes.fontes {
        ids.push(adicionar(motor, fonte, &pasta, opcoes).await?);
    }

    let mut retratos = motor.assinar();
    let mut mostrados = Vec::new();
    loop {
        let retrato = retratos.borrow_and_update().clone();
        mostrar(&retrato, &ids, &mut mostrados);
        if opcoes.sair_ao_concluir && acabou(&retrato, &ids)? {
            return Ok(());
        }
        tokio::select! {
            mudou = retratos.changed() => if mudou.is_err() { return Ok(()) },
            _ = tokio::signal::ctrl_c() => return Ok(()),
        }
    }
}

async fn adicionar(motor: &Motor, fonte: &Path, pasta: &Path, opcoes: &Baixar) -> Result<Id, Erro> {
    let fonte = match fonte.to_str() {
        Some(magnet) if magnet.starts_with("magnet:") => Fonte::Magnet(magnet.to_owned()),
        _ => Fonte::Arquivo(fonte.to_owned()),
    };
    let previa = motor.previa(fonte).await?;
    let adicao = Adicao {
        pasta: pasta.to_owned(),
        arquivos: opcoes.so.clone(),
        usar_existentes: opcoes.usar_existentes,
        ..Default::default()
    };
    motor.adicionar(previa.id, adicao).await?;
    Ok(previa.id)
}

/// Uma linha por torrent pedido, só quando o estado ou a porcentagem muda.
fn mostrar(retrato: &Retrato, ids: &[Id], mostrados: &mut Vec<String>) {
    mostrados.resize(ids.len(), String::new());
    for (torrent, mostrado) in pedidos(retrato, ids).zip(mostrados) {
        let feito = formato::porcentagem(torrent.baixado, torrent.tamanho);
        let marca = format!("{feito:>4}  {:<18}  {}", torrent.estado, torrent.nome);
        if marca == *mostrado {
            continue;
        }
        let andamento = match torrent.estado {
            Estado::Baixando => format!(
                "  {}  {}",
                formato::velocidade(torrent.descida),
                formato::tempo_restante(torrent.resta)
            ),
            _ => String::new(),
        };
        println!("{marca}{andamento}");
        *mostrado = marca;
    }
}

/// Verdadeiro quando não há mais o que baixar.
fn acabou(retrato: &Retrato, ids: &[Id]) -> Result<bool, Erro> {
    let concluido = |estado| matches!(estado, Estado::Semeando | Estado::Concluido);
    let falhou = pedidos(retrato, ids).find(|torrent| torrent.estado == Estado::ComErro);
    if pedidos(retrato, ids)
        .any(|torrent| !concluido(torrent.estado) && torrent.estado != Estado::ComErro)
    {
        return Ok(false);
    }
    match falhou {
        Some(torrent) => {
            let motivo = torrent.erro.as_deref().unwrap_or("sem detalhe");
            Err(Erro::Motor(format!("{}: {motivo}", torrent.nome)))
        }
        None => Ok(true),
    }
}

fn pedidos<'a>(retrato: &'a Retrato, ids: &'a [Id]) -> impl Iterator<Item = &'a Resumo> {
    retrato
        .torrents
        .iter()
        .filter(|torrent| ids.contains(&torrent.id))
}
