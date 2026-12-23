//! API pública do motor, a mesma para a janela e para a linha de comando.

use std::{
    collections::HashMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use correnteza_nucleo::{
    Adicao, Config, Erro, Fonte, Id, Previa, Rede, Retrato,
    caminho::{self, Regras},
};
use tokio::{sync::watch, task::JoinHandle};

use crate::{
    controle::{Item, escolhidos},
    destino,
    rqbit::{Sessao, Torrent},
};

const MAX_TORRENT: u64 = 32 << 20;
const CICLO: Duration = Duration::from_millis(500);
const PRAZO_PARA_FECHAR: Duration = Duration::from_secs(5);

/// Pasta de estado usada quando ninguém escolhe outra.
///
/// # Errors
/// `Disco` se o sistema não informa a pasta da pessoa.
pub fn pasta_estado_padrao() -> Result<PathBuf, Erro> {
    directories::ProjectDirs::from("", "", "Correnteza")
        .map(|pastas| pastas.data_dir().to_owned())
        .ok_or_else(|| Erro::Disco("não achei a pasta da pessoa; use --estado".to_owned()))
}

pub struct Motor {
    interno: Arc<Interno>,
    laco: JoinHandle<()>,
}

struct Interno {
    sessao: Sessao,
    itens: Mutex<Vec<Item>>,
    /// Torrents já lidos por `previa`, à espera de `adicionar`.
    previas: Mutex<HashMap<Id, Arc<Torrent>>>,
    config: Config,
    retrato: watch::Sender<Arc<Retrato>>,
    /// Uma adição por vez: duas ao mesmo tempo passariam as duas pela conferência do destino.
    adicionando: tokio::sync::Mutex<()>,
}

impl Motor {
    /// Abre a sessão guardada em `pasta_estado` e começa a publicar retratos.
    /// Sem `rede`, usa a pública com porta sorteada.
    ///
    /// # Errors
    /// `Disco` se a pasta não pode ser criada; `Motor` se a porta está ocupada ou o estado é ilegível.
    pub async fn abrir(pasta_estado: &Path, rede: Option<Rede>) -> Result<Self, Erro> {
        std::fs::create_dir_all(pasta_estado)
            .map_err(|erro| Erro::Disco(format!("{}: {erro}", pasta_estado.display())))?;
        let rede = rede.unwrap_or_else(|| Rede::publica(0));
        let config = Config::nova(pasta_de_downloads(), rede);
        let sessao = Sessao::abrir(pasta_estado, config.pasta_padrao.clone(), rede).await?;
        let itens = adotar(&sessao);
        let vazio = Retrato {
            serie: 0,
            torrents: Vec::new(),
            descida: 0,
            subida: 0,
            config: config.clone(),
        };
        let interno = Arc::new(Interno {
            sessao,
            itens: Mutex::new(itens),
            previas: Mutex::default(),
            config,
            retrato: watch::Sender::new(Arc::new(vazio)),
            adicionando: tokio::sync::Mutex::default(),
        });
        interno.publicar();
        let laco = tokio::spawn({
            let interno = interno.clone();
            async move {
                let mut relogio = tokio::time::interval(CICLO);
                loop {
                    relogio.tick().await;
                    interno.publicar();
                }
            }
        });
        Ok(Self { interno, laco })
    }

    /// Lê e confere o torrent. Não escreve nada em disco.
    ///
    /// # Errors
    /// `Disco`, `TorrentInvalido` ou `CaminhoRecusado`.
    pub async fn previa(&self, fonte: Fonte) -> Result<Previa, Erro> {
        let Fonte::Arquivo(caminho) = fonte else {
            return Err(Erro::Motor(
                "magnet ainda não é aceito nesta versão".to_owned(),
            ));
        };
        let torrent = Torrent::ler(ler_com_teto(&caminho)?, Regras::deste_sistema())?;
        let previa = torrent.previa.clone();
        trancar(&self.interno.previas).insert(previa.id, Arc::new(torrent));
        Ok(previa)
    }

    /// Põe na lista um torrent que passou por `previa`. Repetir o mesmo pedido não duplica.
    ///
    /// # Errors
    /// `Motor` se o torrent já está na lista com outra pasta ou outros arquivos: o item fica como estava.
    /// `NaoEncontrado` sem prévia; `Disco`, `DestinoDeOutro`, `CaminhoRecusado`, `ArquivoMaior` ou
    /// `DestinoOcupado` se o destino não serve. Em todos eles nada é gravado.
    pub async fn adicionar(&self, id: Id, adicao: Adicao) -> Result<(), Erro> {
        let _vez = self.interno.adicionando.lock().await;
        if let Some(item) = trancar(&self.interno.itens)
            .iter()
            .find(|item| item.previa.id == id)
        {
            return conferir_repetido(item, &adicao);
        }
        let torrent = trancar(&self.interno.previas)
            .get(&id)
            .cloned()
            .ok_or(Erro::NaoEncontrado(id))?;
        let previa = &torrent.previa;
        conferir_escolha(previa, adicao.arquivos.as_deref())?;

        let pasta = destino::pasta_escolhida(&adicao.pasta)?;
        let destino = caminho::destino(&pasta, previa);
        self.recusar_destino_de_outro(previa, &destino)?;
        destino::conferir(&pasta, &destino, &previa.arquivos, adicao.usar_existentes)?;

        let punho = self
            .interno
            .sessao
            .adicionar(&torrent, &destino, adicao.arquivos.clone(), adicao.parado)
            .await?;
        let item = Item::novo(
            punho,
            previa.clone(),
            destino,
            adicao.arquivos.as_deref(),
            adicao.parado,
        );
        let posicao = if adicao.no_topo { 0 } else { usize::MAX };
        {
            let mut itens = trancar(&self.interno.itens);
            let posicao = posicao.min(itens.len());
            itens.insert(posicao, item);
        }
        trancar(&self.interno.previas).remove(&id);
        self.interno.publicar();
        Ok(())
    }

    pub fn retrato(&self) -> Arc<Retrato> {
        self.interno.retrato.borrow().clone()
    }

    pub fn assinar(&self) -> watch::Receiver<Arc<Retrato>> {
        self.interno.retrato.subscribe()
    }

    /// # Errors
    /// `Motor` se a sessão não parar em 5 segundos.
    pub async fn fechar(self) -> Result<(), Erro> {
        self.laco.abort();
        tokio::time::timeout(PRAZO_PARA_FECHAR, self.interno.sessao.fechar())
            .await
            .map_err(|_| Erro::Motor("a sessão não fechou em 5 segundos".to_owned()))
    }

    fn recusar_destino_de_outro(&self, previa: &Previa, destino: &Path) -> Result<(), Erro> {
        let novos: Vec<_> = previa
            .arquivos
            .iter()
            .map(|arquivo| destino.join(&arquivo.caminho))
            .collect();
        for item in trancar(&self.interno.itens).iter() {
            let ocupados: Vec<_> = item.caminhos().collect();
            if let Some(caminho) = caminho::conflito(&novos, &ocupados) {
                return Err(Erro::DestinoDeOutro {
                    caminho: caminho.to_owned(),
                    de: item.previa.id,
                });
            }
        }
        Ok(())
    }
}

impl Drop for Motor {
    fn drop(&mut self) {
        self.laco.abort();
    }
}

impl Interno {
    /// Só publica quando algo mudou: quem assina não acorda à toa.
    fn publicar(&self) {
        let torrents: Vec<_> = trancar(&self.itens)
            .iter_mut()
            .zip(0..)
            .map(|(item, ordem)| item.resumir(ordem))
            .collect();
        self.retrato.send_if_modified(|atual| {
            if atual.serie > 0 && atual.torrents == torrents {
                return false;
            }
            *atual = Arc::new(Retrato {
                serie: atual.serie + 1,
                descida: torrents.iter().map(|torrent| torrent.descida).sum(),
                subida: torrents.iter().map(|torrent| torrent.subida).sum(),
                torrents,
                config: self.config.clone(),
            });
            true
        });
    }
}

/// Traz para a lista o que a librqbit guardou da sessão anterior.
fn adotar(sessao: &Sessao) -> Vec<Item> {
    let mut itens = Vec::new();
    for punho in sessao.torrents() {
        let torrent = match punho.torrent() {
            Ok(torrent) => torrent,
            Err(erro) => {
                tracing::error!(%erro, "torrent guardado não pôde ser lido e ficou fora da lista");
                continue;
            }
        };
        let destino = punho.destino().to_owned();
        let (arquivos, pausado) = (punho.arquivos(), punho.pausado());
        itens.push(Item::novo(
            punho,
            torrent.previa,
            destino,
            arquivos.as_deref(),
            pausado,
        ));
    }
    itens
}

/// Só aceita o pedido que o item da lista já atende.
fn conferir_repetido(item: &Item, adicao: &Adicao) -> Result<(), Erro> {
    let previa = &item.previa;
    conferir_escolha(previa, adicao.arquivos.as_deref())?;
    let destino = caminho::destino(&destino::pasta_escolhida(&adicao.pasta)?, previa);
    let da_lista = item.punho.arquivos();
    if destino == item.destino
        && escolhidos(previa, da_lista.as_deref())
            .eq(escolhidos(previa, adicao.arquivos.as_deref()))
    {
        return Ok(());
    }
    Err(Erro::Motor(format!(
        "\"{}\" já está na lista, em {}, com {} de {} arquivos; este pedido é diferente e não foi atendido",
        previa.nome,
        item.destino.display(),
        escolhidos(previa, da_lista.as_deref()).count(),
        previa.arquivos.len(),
    )))
}

fn conferir_escolha(previa: &Previa, escolhidos: Option<&[usize]>) -> Result<(), Erro> {
    let Some(escolhidos) = escolhidos else {
        return Ok(());
    };
    if escolhidos.is_empty() {
        return Err(Erro::Motor("escolha pelo menos um arquivo".to_owned()));
    }
    let existe = |indice: &usize| {
        previa
            .arquivos
            .iter()
            .any(|arquivo| arquivo.indice == *indice)
    };
    match escolhidos.iter().find(|indice| !existe(indice)) {
        Some(indice) => Err(Erro::Motor(format!(
            "o torrent não tem o arquivo de índice {indice}"
        ))),
        None => Ok(()),
    }
}

fn ler_com_teto(caminho: &Path) -> Result<Vec<u8>, Erro> {
    let falha = |erro: std::io::Error| Erro::Disco(format!("{}: {erro}", caminho.display()));
    let grande = || Erro::TorrentInvalido(format!("{} passa de 32 MiB", caminho.display()));
    let dados = std::fs::metadata(caminho).map_err(falha)?;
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
        .map_err(falha)?;
    if bytes.len() as u64 > MAX_TORRENT {
        return Err(grande());
    }
    Ok(bytes)
}

fn pasta_de_downloads() -> PathBuf {
    directories::UserDirs::new()
        .map(|pessoa| {
            pessoa
                .download_dir()
                .unwrap_or_else(|| pessoa.home_dir())
                .to_owned()
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Pânico em outra thread não corrompe estes dados: cada trecho travado só lê ou troca um valor inteiro.
fn trancar<T>(trava: &Mutex<T>) -> MutexGuard<'_, T> {
    trava.lock().unwrap_or_else(PoisonError::into_inner)
}
