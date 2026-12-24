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
use correnteza_motor::{Motor, pasta_estado_padrao, previa_do_arquivo, ultimo_retrato};
use correnteza_nucleo::{
    Adicao, Config, Erro, Estado, Fonte, Id, Previa, Rede, Resumo, Retrato, formato,
};
use serde_json::json;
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
    /// Responde em JSON, um objeto por linha
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    comando: Comando,
}

#[derive(Subcommand)]
enum Comando {
    /// Mostra os arquivos de um .torrent ou de um magnet, com o índice de cada um
    Arquivos { fonte: String },
    /// Adiciona torrents e mostra o progresso
    Baixar(Baixar),
    /// Baixa e semeia o que está na lista, até Ctrl-C
    Rodar,
    /// Mostra a lista como foi gravada pela última vez, mesmo com o Correnteza aberto
    Lista,
    /// Pausa um torrent
    Pausar { id: String },
    /// Retoma um torrent ou tenta de novo o que está com erro
    Retomar { id: String },
    /// Confere de novo cada pedaço no disco
    Verificar { id: String },
    /// Tira um torrent da lista
    Remover {
        id: String,
        /// Apaga também os arquivos do torrent
        #[arg(long)]
        apagar_arquivos: bool,
    },
    /// Muda o lugar de um torrent na fila
    Fila {
        id: String,
        /// 1 é o topo
        #[arg(value_parser = clap::value_parser!(u32).range(1..))]
        posicao: u32,
    },
    /// Mostra ou muda os limites de velocidade de todos os torrents
    Limite {
        /// Por segundo, como 500K ou 2M. 0 tira o limite
        #[arg(long, value_name = "N", value_parser = ler_limite)]
        descida: Option<u32>,
        /// Por segundo, como 500K ou 2M. 0 tira o limite
        #[arg(long, value_name = "N", value_parser = ler_limite)]
        subida: Option<u32>,
    },
    /// Cria um .torrent a partir de um arquivo ou de uma pasta
    Criar(Criar),
}

#[derive(Args)]
struct Baixar {
    /// Arquivos .torrent ou magnets
    #[arg(required = true, value_name = "FONTE")]
    fontes: Vec<String>,
    /// Onde salvar [padrão: a pasta de downloads]
    #[arg(long)]
    pasta: Option<PathBuf>,
    /// Índices dos arquivos a baixar, separados por vírgula. Vale para uma fonte só
    #[arg(long, value_delimiter = ',', value_name = "ÍNDICES")]
    so: Option<Vec<usize>>,
    /// Adiciona parado e sai
    #[arg(long)]
    parado: bool,
    /// Usa os arquivos que já estão no destino, depois de conferir cada pedaço
    #[arg(long)]
    usar_existentes: bool,
    /// Pausa cada um ao enviar esta proporção do tamanho, como 1.5, e então sai
    #[arg(long, value_name = "RATIO", value_parser = ler_ratio, conflicts_with = "parado")]
    ate_ratio: Option<f64>,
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

fn ler_limite(texto: &str) -> Result<u32, String> {
    u32::try_from(formato::ler_bytes(texto)?).map_err(|_| format!("\"{texto}\" passa de 4 GiB/s"))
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
    let filtro =
        EnvFilter::try_from_env("CORRENTEZA_LOG").unwrap_or_else(|_| EnvFilter::new("off"));
    tracing_subscriber::fmt()
        .with_env_filter(filtro)
        .with_writer(std::io::stderr)
        .init();

    let Err(erro) = executar(&Cli::parse()).await else {
        return ExitCode::SUCCESS;
    };
    writeln!(std::io::stderr(), "correnteza: {erro}").ok();
    match erro {
        Erro::EstadoEmUso => ExitCode::from(3),
        _ => ExitCode::FAILURE,
    }
}

async fn executar(cli: &Cli) -> Result<(), Erro> {
    match &cli.comando {
        Comando::Criar(opcoes) => return criar(opcoes).await,
        Comando::Arquivos { fonte } if !e_magnet(fonte) => {
            mostrar_arquivos(cli, &previa_do_arquivo(Path::new(fonte))?);
            return Ok(());
        }
        _ => {}
    }
    let estado = match &cli.estado {
        Some(estado) => estado.clone(),
        None => pasta_estado_padrao()?,
    };
    if matches!(cli.comando, Comando::Lista) {
        return lista(cli, &estado);
    }
    if let Comando::Baixar(opcoes) = &cli.comando
        && opcoes.so.is_some()
        && opcoes.fontes.len() > 1
    {
        Cli::command()
            .error(ArgumentConflict, "--so vale para uma fonte só")
            .exit();
    }
    let motor = Motor::abrir(&estado, cli.so_local.map(Rede::so_local)).await?;
    let resultado = agir(cli, &motor).await;
    let fechado = motor.fechar().await;
    resultado.and(fechado)
}

/// Os comandos que precisam do motor. Quem chama o fecha, com erro ou sem.
async fn agir(cli: &Cli, motor: &Motor) -> Result<(), Erro> {
    match &cli.comando {
        Comando::Arquivos { fonte } => return arquivos_do_magnet(cli, motor, fonte).await,
        Comando::Baixar(opcoes) => return baixar(cli, motor, opcoes).await,
        Comando::Rodar => return acompanhar(cli, motor, None, None).await,
        Comando::Pausar { id } => motor.pausar(achar(motor, id)?).await?,
        Comando::Retomar { id } => motor.retomar(achar(motor, id)?).await?,
        Comando::Verificar { id } => verificar(motor, achar(motor, id)?).await?,
        Comando::Remover {
            id,
            apagar_arquivos,
        } => motor.remover(achar(motor, id)?, *apagar_arquivos).await?,
        Comando::Fila { id, posicao } => {
            motor.mover_na_fila(achar(motor, id)?, posicao - 1).await?;
        }
        Comando::Limite { descida, subida } => {
            limitar(cli, motor, *descida, *subida).await?;
        }
        Comando::Lista | Comando::Criar(_) => {}
    }
    if cli.json {
        escrever(json!(*motor.retrato()));
    }
    Ok(())
}

/// Aceita o começo do info hash, desde que só um torrent comece assim.
fn achar(motor: &Motor, prefixo: &str) -> Result<Id, Erro> {
    let prefixo = prefixo.to_ascii_lowercase();
    let mut achados = motor
        .retrato()
        .torrents
        .iter()
        .map(|torrent| torrent.id)
        .filter(|id| !prefixo.is_empty() && id.to_string().starts_with(&prefixo))
        .collect::<Vec<_>>()
        .into_iter();
    match (achados.next(), achados.next()) {
        (Some(id), None) => Ok(id),
        (None, _) => Err(Erro::Motor(format!(
            "nenhum torrent da lista começa com \"{prefixo}\""
        ))),
        _ => Err(Erro::Motor(format!(
            "mais de um torrent começa com \"{prefixo}\"; escreva mais dígitos"
        ))),
    }
}

/// Espera a conferência: sair antes a deixaria para a próxima abertura.
async fn verificar(motor: &Motor, id: Id) -> Result<(), Erro> {
    motor.verificar(id).await?;
    let mut retratos = motor.assinar();
    let terminou = |retrato: &std::sync::Arc<Retrato>| {
        !retrato
            .torrents
            .iter()
            .any(|torrent| torrent.id == id && torrent.estado == Estado::Verificando)
    };
    tokio::select! {
        retrato = retratos.wait_for(terminou) => match retrato {
            Ok(retrato) => falha_de(pedidos(&retrato, Some(&[id]))),
            Err(_) => Ok(()),
        },
        _ = tokio::signal::ctrl_c() => Ok(()),
    }
}

async fn limitar(
    cli: &Cli,
    motor: &Motor,
    descida: Option<u32>,
    subida: Option<u32>,
) -> Result<(), Erro> {
    let mut config = motor.retrato().config.clone();
    if descida.is_some() || subida.is_some() {
        // Sem a opção, fica como está; com 0, sai o limite.
        let novo =
            |pedido: Option<u32>, atual| pedido.map_or(atual, |n| Some(n).filter(|n| *n > 0));
        config = Config {
            limite_descida: novo(descida, config.limite_descida),
            limite_subida: novo(subida, config.limite_subida),
            ..config
        };
        motor.configurar(config.clone()).await?;
    }
    if !cli.json {
        let texto = |limite: Option<u32>| {
            limite.map_or_else(
                || "sem limite".to_owned(),
                |n| formato::velocidade(n.into()),
            )
        };
        escrever(format_args!("descida: {}", texto(config.limite_descida)));
        escrever(format_args!("subida: {}", texto(config.limite_subida)));
    }
    Ok(())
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
    escrever(opcoes.saida.display());
    Ok(())
}

fn lista(cli: &Cli, estado: &Path) -> Result<(), Erro> {
    let retrato = ultimo_retrato(estado)?;
    let torrents = retrato.as_ref().map_or(&[][..], |r| &r.torrents);
    if cli.json {
        // Sem retrato gravado não há linha: inventar uma config vazia enganaria quem lê.
        if let Some(retrato) = &retrato {
            escrever(json!(retrato));
        }
        return Ok(());
    }
    if torrents.is_empty() {
        escrever("nenhum torrent na lista");
    }
    for torrent in torrents {
        let ratio = formato::ratio(torrent.enviado, torrent.tamanho);
        escrever(format_args!("{}  ratio {ratio}", linha(torrent)));
    }
    Ok(())
}

fn linha(torrent: &Resumo) -> String {
    let id = torrent.id.to_string();
    let feito = formato::porcentagem(torrent.baixado, torrent.tamanho);
    let erro = torrent
        .erro
        .as_deref()
        .map_or_else(String::new, |erro| format!(": {erro}"));
    format!(
        "{}  {feito:>4}  {:<18}  {}{erro}",
        &id[..8],
        torrent.estado,
        torrent.nome
    )
}

fn e_magnet(fonte: &str) -> bool {
    fonte.starts_with("magnet:")
}

fn mostrar_arquivos(cli: &Cli, previa: &Previa) {
    if cli.json {
        escrever(json!(previa));
        return;
    }
    escrever(format_args!(
        "{}  ({})",
        previa.nome,
        formato::bytes(previa.total)
    ));
    for arquivo in &previa.arquivos {
        escrever(format_args!(
            "{:>4}  {:>10}  {}",
            arquivo.indice,
            formato::bytes(arquivo.tamanho),
            arquivo.caminho.display()
        ));
    }
}

/// Buscar metadados põe o magnet na lista: quem só quer ver os arquivos sai como entrou.
async fn arquivos_do_magnet(cli: &Cli, motor: &Motor, magnet: &str) -> Result<(), Erro> {
    let antes: Vec<Id> = motor.retrato().torrents.iter().map(|t| t.id).collect();
    let previa = tokio::select! {
        previa = motor.previa(Fonte::Magnet(magnet.to_owned())) => Some(previa),
        _ = tokio::signal::ctrl_c() => None,
    };
    let novos: Vec<Id> = motor
        .retrato()
        .torrents
        .iter()
        .map(|t| t.id)
        .filter(|id| !antes.contains(id))
        .collect();
    for id in novos {
        motor.remover(id, false).await?;
    }
    if let Some(previa) = previa {
        mostrar_arquivos(cli, &previa?);
    }
    Ok(())
}

async fn baixar(cli: &Cli, motor: &Motor, opcoes: &Baixar) -> Result<(), Erro> {
    let pasta = opcoes
        .pasta
        .clone()
        .unwrap_or_else(|| motor.retrato().config.pasta_padrao.clone());
    let mut ids = Vec::new();
    for fonte in &opcoes.fontes {
        let adicao = Adicao {
            pasta: pasta.clone(),
            arquivos: opcoes.so.clone(),
            parado: opcoes.parado,
            usar_existentes: opcoes.usar_existentes,
            ..Default::default()
        };
        ids.push(adicionar(motor, fonte, adicao).await?);
    }
    acompanhar(cli, motor, Some(&ids), Some(opcoes)).await
}

async fn adicionar(motor: &Motor, fonte: &str, adicao: Adicao) -> Result<Id, Erro> {
    // O magnet guarda o pedido e volta na hora: ele vale mesmo se o processo morrer antes dos metadados.
    if e_magnet(fonte) {
        return motor.adicionar_magnet(fonte.to_owned(), adicao).await;
    }
    let previa = motor.previa(Fonte::Arquivo(fonte.into())).await?;
    motor.adicionar(previa.id, adicao).await?;
    Ok(previa.id)
}

/// Mostra o andamento até Ctrl-C ou até não haver mais o que esperar. Sem `ids`, é a lista toda.
async fn acompanhar(
    cli: &Cli,
    motor: &Motor,
    ids: Option<&[Id]>,
    opcoes: Option<&Baixar>,
) -> Result<(), Erro> {
    let mut retratos = motor.assinar();
    let mut mostrados = HashMap::new();
    // Um só para o laço todo: um novo a cada volta perderia o Ctrl-C que chegasse entre duas.
    let mut interrompido = pin!(tokio::signal::ctrl_c());
    loop {
        let retrato = retratos.borrow_and_update().clone();
        mostrar(cli, &retrato, ids, &mut mostrados);
        if let Some(opcoes) = opcoes {
            if let Some(alvo) = opcoes.ate_ratio {
                pausar_na_meta(motor, &retrato, ids, alvo).await?;
            }
            if acabou(&retrato, ids, opcoes)? {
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
    motor: &Motor,
    retrato: &Retrato,
    ids: Option<&[Id]>,
    alvo: f64,
) -> Result<(), Erro> {
    for torrent in pedidos(retrato, ids) {
        if torrent.estado == Estado::Semeando && atingiu(torrent, alvo) {
            motor.pausar(torrent.id).await?;
        }
    }
    Ok(())
}

fn atingiu(torrent: &Resumo, ratio: f64) -> bool {
    torrent.enviado as f64 >= ratio * torrent.tamanho as f64
}

/// Em JSON, um retrato por linha. Em texto, uma linha por torrent quando o estado ou a porcentagem muda.
fn mostrar(cli: &Cli, retrato: &Retrato, ids: Option<&[Id]>, mostrados: &mut HashMap<Id, String>) {
    if cli.json {
        escrever(json!(retrato));
        return;
    }
    for torrent in pedidos(retrato, ids) {
        let marca = linha(torrent);
        if mostrados.get(&torrent.id) == Some(&marca) {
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
        escrever(format_args!("{marca}{andamento}"));
        mostrados.insert(torrent.id, marca);
    }
}

/// Verdadeiro quando o pedido não tem mais o que esperar.
///
/// # Errors
/// O motivo de quem ficou com erro, quando os outros já terminaram.
fn acabou(retrato: &Retrato, ids: Option<&[Id]>, opcoes: &Baixar) -> Result<bool, Erro> {
    // A meta dos ajustes, se menor, para o torrent antes: esperar pela do pedido não acabaria.
    let meta = opcoes.ate_ratio.map(|pedida| {
        let guardada = retrato.config.alvo_ratio.map_or(pedida, f64::from);
        pedida.min(guardada)
    });
    let esperando = |torrent: &Resumo| match torrent.estado {
        Estado::ComErro => false,
        Estado::Semeando => meta.is_some(),
        // "Concluído" também é o instante entre a conferência e a fila começar a semear.
        Estado::Concluido => meta.is_some_and(|meta| !atingiu(torrent, meta)),
        // Com `--parado` não há download a esperar, e os metadados de um magnet podem nunca chegar.
        Estado::Parado | Estado::BuscandoMetadados => !opcoes.parado,
        _ => true,
    };
    if pedidos(retrato, ids).any(esperando) {
        return Ok(false);
    }
    let tudo_com_erro = pedidos(retrato, ids).all(|t| t.estado == Estado::ComErro);
    // Sem pedir para sair, continua semeando o que deu certo.
    if !tudo_com_erro && !opcoes.sair_ao_concluir && !opcoes.parado && opcoes.ate_ratio.is_none() {
        return Ok(false);
    }
    falha_de(pedidos(retrato, ids)).map(|()| true)
}

fn falha_de<'a>(mut torrents: impl Iterator<Item = &'a Resumo>) -> Result<(), Erro> {
    match torrents.find(|torrent| torrent.estado == Estado::ComErro) {
        Some(torrent) => {
            let motivo = torrent.erro.as_deref().unwrap_or("sem detalhe");
            Err(Erro::Motor(format!("{}: {motivo}", torrent.nome)))
        }
        None => Ok(()),
    }
}

fn pedidos<'a>(retrato: &'a Retrato, ids: Option<&'a [Id]>) -> impl Iterator<Item = &'a Resumo> {
    retrato
        .torrents
        .iter()
        .filter(move |torrent| ids.is_none_or(|ids| ids.contains(&torrent.id)))
}
