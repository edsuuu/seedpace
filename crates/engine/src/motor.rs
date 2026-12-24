//! API pública do motor, a mesma para a janela e para a linha de comando.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

use seedpace_core::{
    AddOptions, Config, Details, Error, Id, Network, Preview, Snapshot, Source, State, Summary,
    path::{self, Rules},
    queue::{self, Action},
    state::{Condition, Intent},
};
use tokio::{sync::watch, task::JoinHandle};

use crate::{
    controle::{Busca, Item, escolhidos},
    destination,
    guarda::{Guarda, Registro, SavedState, ler_com_teto},
    rqbit::{self, Ficha, Ima, Sessao, Torrent},
};

const CICLO: Duration = Duration::from_millis(500);
const CICLOS_ENTRE_GRAVACOES: u32 = 60;
const PRAZO_PARA_FECHAR: Duration = Duration::from_secs(5);
/// Há discos que guardam a hora do arquivo com 2 segundos de precisão.
const FOLGA_DO_RELOGIO: Duration = Duration::from_secs(5);

/// Pasta de estado usada quando ninguém escolhe outra.
///
/// # Errors
/// `Disk` se o sistema não informa a pasta da pessoa.
pub fn pasta_estado_padrao() -> Result<PathBuf, Error> {
    directories::ProjectDirs::from("", "", "Correnteza")
        .map(|pastas| pastas.data_dir().to_owned())
        .ok_or_else(|| Error::Disk("não achei a pasta da pessoa; use --estado".to_owned()))
}

/// A prévia de um `.torrent` sem abrir o motor. Não escreve nada.
///
/// # Errors
/// `Disk`, `InvalidTorrent` ou `PathRejected`.
pub fn previa_do_arquivo(path: &Path) -> Result<Preview, Error> {
    Ok(Torrent::ler(ler_com_teto(path)?, Rules::for_this_system())?.previa)
}

/// O torrent que o magnet aponta, sem abrir nada: a janela pergunta antes de pôr na lista.
///
/// # Errors
/// `InvalidTorrent` se não é um magnet com info hash v1.
pub fn id_do_magnet(magnet: &str) -> Result<Id, Error> {
    Ok(Ima::ler(magnet)?.id)
}

pub struct Engine {
    interno: Arc<Interno>,
    laco: JoinHandle<()>,
}

struct Interno {
    sessao: Sessao,
    itens: Mutex<Vec<Item>>,
    /// Torrents já lidos por `previa`, à espera de `adicionar`.
    previas: Mutex<HashMap<Id, Arc<Torrent>>>,
    guarda: Mutex<Guarda>,
    ajustes: Mutex<Ajustes>,
    /// A que está em uso. Trocar a rede nos ajustes só vale ao reabrir.
    network: Network,
    retrato: watch::Sender<Arc<Snapshot>>,
    /// Uma mudança por vez: duas adições ao mesmo tempo passariam as duas pela conferência do destino,
    /// e uma remoção no meio de uma verificação traria o torrent de volta.
    vez: tokio::sync::Mutex<()>,
    aberto_em: SystemTime,
}

#[derive(Clone)]
struct Ajustes {
    /// A que vai para o disco.
    guardada: Config,
    /// A do retrato. Só a rede pode ser diferente: `abrir` aceita uma que vale só nesta sessão.
    mostrada: Config,
}

impl Engine {
    /// Abre a sessão guardada em `pasta_estado` e começa a publicar retratos. Se a sessão anterior
    /// não fechou direito, confere todos os torrents por inteiro.
    /// Sem `network`, usa a guardada; no primeiro uso, a pública com porta sorteada.
    ///
    /// # Errors
    /// `StateInUse` se outro Seedpace usa a pasta; `Disk` se ela não serve; `Engine` se a porta está ocupada.
    pub async fn abrir(pasta_estado: &Path, network: Option<Network>) -> Result<Self, Error> {
        let (mut guarda, state) = Guarda::abrir(pasta_estado)?;
        let caiu = state.as_ref().is_none_or(|state| state.sessao_aberta);
        let mut state = state.unwrap_or_else(|| SavedState {
            sessao_aberta: true,
            config: Config::new(pasta_de_downloads(), Network::public(0)),
            torrents: Vec::new(),
        });
        adotar(pasta_estado, &guarda, &mut state.torrents);
        if caiu {
            rqbit::apagar_mapas(pasta_estado)?;
        }
        state.sessao_aberta = true;
        guarda.gravar(&state)?;
        rqbit::guardar_lista_a_parte(pasta_estado)?;

        let config = Config {
            network: network.unwrap_or(state.config.network),
            ..state.config.clone()
        };
        let aberto_em = SystemTime::now() - FOLGA_DO_RELOGIO;
        let sessao = match Sessao::abrir(pasta_estado, &config).await {
            Ok(sessao) => sessao,
            Err(error) => {
                // Nada foi escrito: a próxima abertura não precisa conferir tudo.
                state.sessao_aberta = false;
                guarda.gravar(&state)?;
                return Err(error);
            }
        };
        let vazio = Snapshot {
            serial: 0,
            torrents: Vec::new(),
            down_rate: 0,
            up_rate: 0,
            config: config.clone(),
        };
        let interno = Arc::new(Interno {
            sessao,
            itens: Mutex::new(state.torrents.into_iter().map(Item::guardado).collect()),
            previas: Mutex::default(),
            guarda: Mutex::new(guarda),
            network: config.network,
            ajustes: Mutex::new(Ajustes {
                guardada: state.config,
                mostrada: config,
            }),
            retrato: watch::Sender::new(Arc::new(vazio)),
            vez: tokio::sync::Mutex::default(),
            aberto_em,
        });
        interno.recolocar_todos().await;
        interno.publicar();
        let laco = tokio::spawn(interno.clone().controlar());
        Ok(Self { interno, laco })
    }

    /// Lê e confere o torrent. Não escreve nada na pasta de destino.
    ///
    /// Magnet entra na lista na hora e só volta quando os metadados chegam. Soltar este futuro
    /// não cancela a busca; quem cancela é `remover`.
    ///
    /// # Errors
    /// `Disk`, `InvalidTorrent`, `PathRejected`, ou `NotFound` se o magnet foi removido.
    pub async fn previa(&self, fonte: Source) -> Result<Preview, Error> {
        let id = match fonte {
            Source::File(path) => {
                let torrent = Torrent::ler(ler_com_teto(&path)?, Rules::for_this_system())?;
                let previa = torrent.previa.clone();
                trancar(&self.interno.previas).insert(previa.id, Arc::new(torrent));
                return Ok(previa);
            }
            Source::Magnet(magnet) => self.interno.registrar_magnet(&magnet, None).await?,
            Source::Pending(id) => {
                return self.interno.com_item(id, |item| {
                    item.previa()
                        .map(|previa| previa.as_ref().clone())
                        .ok_or_else(|| {
                            Error::Engine("os metadados do magnet ainda não chegaram".to_owned())
                        })
                })?;
            }
        };
        self.esperar_metadados(id).await
    }

    /// Põe na lista um torrent que passou por `previa`. Repetir o mesmo pedido não duplica.
    ///
    /// # Errors
    /// `Engine` se o torrent já está na lista com outra pasta ou outros arquivos: o item fica como estava.
    /// `NotFound` sem prévia; `Disk`, `DestinationOwned`, `PathRejected`, `FileLarger` ou
    /// `DestinationOccupied` se o destino não serve. Em todos eles nada é gravado.
    /// Se o destino serve e a librqbit falha, o erro volta e o torrent fica na lista como "com erro".
    /// Repetir o pedido com `use_existing` confirma os arquivos que apareceram depois da falha.
    pub async fn adicionar(&self, id: Id, adicao: AddOptions) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        let resultado = self.interno.adicionar(id, &adicao).await;
        self.interno.publicar();
        resultado
    }

    /// Põe o magnet na lista e volta na hora. `adicao` vale quando os metadados chegarem, mesmo depois
    /// de reabrir. Se o destino for recusado, o torrent fica "com erro" com o motivo.
    ///
    /// # Errors
    /// `InvalidTorrent` se não é um magnet; `Disk` se a pasta não serve; e, se os metadados já
    /// chegaram antes, os mesmos de `adicionar`.
    pub async fn adicionar_magnet(&self, magnet: String, adicao: AddOptions) -> Result<Id, Error> {
        if adicao.files.as_ref().is_some_and(Vec::is_empty) {
            return Err(sem_arquivos());
        }
        let adicao = AddOptions {
            // Caminho relativo mudaria de lugar se o app reabrisse em outra pasta.
            dir: destination::pasta_escolhida(&adicao.dir)?,
            ..adicao
        };
        self.interno.registrar_magnet(&magnet, Some(adicao)).await
    }

    /// # Errors
    /// `NotFound`, `Engine` ou `Disk`.
    pub async fn pausar(&self, id: Id) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        self.interno.parar(id, Intent::PausedByUser).await?;
        self.interno.gravar_e_publicar()
    }

    /// Quem não tem vaga fica na fila. Também é o "tentar de novo" de quem está com erro.
    ///
    /// # Errors
    /// `NotFound`; `Engine` se falta escolher a pasta; ou o motivo de continuar com erro.
    pub async fn retomar(&self, id: Id) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        let regras = self.interno.regras();
        let condition = self.interno.com_item(id, |item| {
            let (fatos, _) = item.fatos();
            item.registro.intent = queue::on_resume(&fatos, &regras);
            if let Some(adicao) = &mut item.registro.adicao {
                adicao.stopped = false;
            }
            fatos.condition
        })?;
        let resultado = if condition == Condition::Paused {
            // Iniciar direto passaria do máximo até a fila pausar alguém.
            self.interno.aplicar_fila().await;
            Ok(())
        } else {
            self.interno.iniciar(id).await
        };
        self.interno.gravar_e_publicar()?;
        resultado
    }

    /// Tira da lista. Com `apagar_arquivos`, apaga só o que é do torrent: arquivo que já estava no
    /// destino e não foi escolhido fica, e também o que espera a confirmação da pessoa. Arquivo maior
    /// que o do torrent fica e volta em `NotDeleted`.
    ///
    /// # Errors
    /// `NotFound`; `Disk` se a lista não pôde ser gravada, e aí nada muda; `NotDeleted` com o que
    /// ficou no disco, e aí o torrent já saiu da lista.
    pub async fn remover(&self, id: Id, apagar_arquivos: bool) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        let interno = &self.interno;
        let (posicao, item) = {
            let mut itens = trancar(&interno.itens);
            let posicao = itens
                .iter()
                .position(|item| item.registro.id == id)
                .ok_or(Error::NotFound(id))?;
            (posicao, itens.remove(posicao))
        };
        // Primeiro a lista: se o processo morrer depois daqui, o torrent não volta para baixar o que foi apagado.
        if let Err(error) = interno.gravar() {
            trancar(&interno.itens).insert(posicao, item);
            return Err(error);
        }
        if let Some(punho) = &item.punho {
            interno.sessao.esquecer(punho).await;
        }
        interno.apagar_mapa(id);
        trancar(&interno.guarda).apagar_torrent(id);
        interno.publicar();
        let remaining = if apagar_arquivos {
            apagar_do_disco(&item)
        } else {
            Vec::new()
        };
        if remaining.is_empty() {
            return Ok(());
        }
        Err(Error::NotDeleted { remaining })
    }

    /// Troca os arquivos que serão baixados.
    ///
    /// # Errors
    /// `NotFound`; `Engine` se o índice não existe, se nada foi escolhido, se falta escolher a pasta ou
    /// se os arquivos estão sendo conferidos.
    pub async fn escolher_arquivos(&self, id: Id, files: Vec<usize>) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        let punho = self.interno.com_item(id, |item| {
            let previa = item.previa().ok_or_else(falta_escolher)?;
            conferir_escolha(previa, Some(&files))?;
            if item.registro.dir.is_none() {
                return Err(falta_escolher());
            }
            if item.punho.is_some()
                && matches!(
                    item.ler().condition,
                    Condition::Checking | Condition::CheckInterrupted
                )
            {
                return Err(Error::Engine(
                    "espere a verificação terminar para mudar os arquivos".to_owned(),
                ));
            }
            Ok(item.punho.clone())
        })??;
        if let Some(punho) = punho {
            self.interno.sessao.escolher(&punho, &files).await?;
        }
        self.interno
            .com_item(id, |item| item.escolher(Some(files)))?;
        self.interno.gravar_e_publicar()
    }

    /// Confere de novo cada pedaço no disco. Se a pasta sumiu, o torrent fica "com erro" e continua na lista.
    ///
    /// # Errors
    /// `NotFound`; `Engine` se falta escolher a pasta; `Disk` ou `FileLarger` se não deu para conferir.
    pub async fn verificar(&self, id: Id) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        self.interno.com_item(id, |item| {
            let tem_pasta = item.registro.dir.is_some();
            tem_pasta.then_some(()).ok_or_else(falta_escolher)
        })??;
        let resultado = self.interno.recolocar(id).await;
        self.interno.gravar_e_publicar()?;
        resultado
    }

    /// Zero é o topo. Posição além do fim é o fim.
    ///
    /// # Errors
    /// `NotFound` ou `Disk`.
    pub async fn mover_na_fila(&self, id: Id, para: u32) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        {
            let mut itens = trancar(&self.interno.itens);
            let de = itens
                .iter()
                .position(|item| item.registro.id == id)
                .ok_or(Error::NotFound(id))?;
            let item = itens.remove(de);
            let para = itens.len().min(para as usize);
            itens.insert(para, item);
        }
        self.interno.gravar_e_publicar()
    }

    /// Fila, meta e limites valem na hora. A rede vale ao reabrir.
    ///
    /// # Errors
    /// `Engine` ou `Disk` se um valor não serve ou se não deu para gravar. Nos dois casos nada muda.
    pub async fn configurar(&self, config: Config) -> Result<(), Error> {
        let _vez = self.interno.vez.lock().await;
        let interno = &self.interno;
        let antes = trancar(&interno.ajustes).clone();
        let mostrada = conferir_config(config, &antes.mostrada)?;
        let network = if mostrada.network == antes.mostrada.network {
            // A pessoa não mexeu nela: a que vale só nesta sessão não vai para o disco.
            antes.guardada.network
        } else {
            mostrada.network
        };
        let (down_rate, up_rate) = (mostrada.down_limit, mostrada.up_limit);
        *trancar(&interno.ajustes) = Ajustes {
            guardada: Config {
                network,
                ..mostrada.clone()
            },
            mostrada,
        };
        if let Err(error) = interno.gravar() {
            *trancar(&interno.ajustes) = antes;
            return Err(error);
        }
        interno.sessao.limitar(down_rate, up_rate);
        interno.publicar();
        Ok(())
    }

    /// Existe em todo estado. Sem os metadados, a lista de arquivos e o mapa vêm vazios.
    ///
    /// # Errors
    /// `NotFound`.
    pub async fn detalhe(&self, id: Id) -> Result<Details, Error> {
        let interno = &self.interno;
        let (guardada, magnet) = interno.com_item(id, |item| {
            (item.ficha.clone(), item.registro.magnet.clone())
        })?;
        let ficha = guardada.or_else(|| {
            let ficha = trancar(&interno.guarda).torrent(id).ok()?.ficha;
            interno
                .com_item(id, |item| item.ficha = Some(ficha.clone()))
                .ok();
            Some(ficha)
        });
        let ficha = ficha.unwrap_or_else(|| Ficha::sem_metadados(id, magnet));
        interno.com_item(id, |item| item.detalhar(ficha))
    }

    pub fn retrato(&self) -> Arc<Snapshot> {
        self.interno.retrato.borrow().clone()
    }

    pub fn assinar(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.interno.retrato.subscribe()
    }

    /// Para a sessão, espera o disco confirmar o que foi baixado e marca o fechamento como limpo.
    ///
    /// # Errors
    /// `Engine` se não terminar em 5 segundos. A próxima abertura confere tudo.
    pub async fn fechar(self) -> Result<(), Error> {
        tokio::time::timeout(PRAZO_PARA_FECHAR, self.interno.fechar(&self.laco))
            .await
            .map_err(|_| Error::Engine("a sessão não fechou em 5 segundos".to_owned()))?
    }

    async fn esperar_metadados(&self, id: Id) -> Result<Preview, Error> {
        let chegou = |retrato: &Arc<Snapshot>| {
            !retrato
                .torrents
                .iter()
                .any(|torrent| torrent.id == id && torrent.state == State::FetchingMetadata)
        };
        // O emissor vive no `self`: a espera só termina pela condição.
        self.assinar().wait_for(chegou).await.ok();
        self.interno.com_item(id, |item| {
            if let Some(previa) = item.previa() {
                return Ok(previa.as_ref().clone());
            }
            Err(item.falha.clone().unwrap_or(Error::NotFound(id)))
        })?
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.laco.abort();
        // As buscas seguram o `Interno`: sem isto, a trava de instância não seria solta.
        for item in trancar(&self.interno.itens).iter_mut() {
            item.busca = None;
        }
    }
}

impl Interno {
    async fn controlar(self: Arc<Self>) {
        let mut relogio = tokio::time::interval(CICLO);
        let mut ciclos = 0;
        loop {
            relogio.tick().await;
            self.publicar();
            // Com uma ação da pessoa em andamento, a vez é dela.
            let Ok(_vez) = self.vez.try_lock() else {
                continue;
            };
            self.aplicar_fila().await;
            ciclos += 1;
            if ciclos % CICLOS_ENTRE_GRAVACOES == 0 {
                self.gravar_ou_avisar();
            }
        }
    }

    /// Todo torrent entra parado na librqbit. Quem deve rodar começa aqui, quando a conferência termina.
    /// Quem chama tem a `vez`.
    async fn aplicar_fila(self: &Arc<Self>) {
        let fatos: Vec<_> = trancar(&self.itens)
            .iter_mut()
            .map(|item| item.fatos().0)
            .collect();
        let acoes = queue::decide(&fatos, &self.regras());
        if acoes.is_empty() {
            return;
        }
        for acao in acoes {
            let resultado = match acao {
                Action::Start(id) => self.iniciar_pela_fila(id).await,
                Action::PauseForQueue(id) => self.parar(id, Intent::PausedByQueue).await,
                Action::PauseForTarget(id) => self.parar(id, Intent::PausedByTarget).await,
            };
            if let Err(error) = resultado {
                tracing::warn!(?acao, %error, "a fila não conseguiu agir");
            }
        }
        self.gravar_ou_avisar();
    }

    async fn iniciar_pela_fila(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        self.com_item(id, |item| {
            if item.registro.intent != Intent::SeedWithoutTarget {
                item.registro.intent = Intent::Run;
            }
        })?;
        self.iniciar(id).await
    }

    fn regras(&self) -> queue::Rules {
        let ajustes = trancar(&self.ajustes);
        queue::Rules {
            max_downloading: ajustes.mostrada.max_downloading,
            ratio_target: ajustes.mostrada.ratio_target,
        }
    }

    /// Só publica quando algo mudou: quem assina não acorda à toa.
    fn publicar(&self) {
        let torrents: Vec<_> = trancar(&self.itens)
            .iter_mut()
            .zip(0..)
            .map(|(item, position)| item.resumir(position))
            .collect();
        let config = trancar(&self.ajustes).mostrada.clone();
        let guarda = trancar(&self.guarda);
        self.retrato.send_if_modified(|atual| {
            if atual.serial > 0 && atual.torrents == torrents && atual.config == config {
                return false;
            }
            let situacoes =
                |lista: &[Summary]| -> Vec<_> { lista.iter().map(|t| (t.id, t.state)).collect() };
            let mudou_a_lista = situacoes(&atual.torrents) != situacoes(&torrents);
            let novo = Snapshot {
                serial: atual.serial + 1,
                down_rate: torrents.iter().map(|torrent| torrent.down_rate).sum(),
                up_rate: torrents.iter().map(|torrent| torrent.up_rate).sum(),
                torrents,
                config,
            };
            // Lista e estados vão para o disco na hora, e antes de alguém ser avisado; progresso e
            // velocidade, junto das gravações do estado.
            if mudou_a_lista {
                guarda.gravar_retrato(&novo);
            }
            *atual = Arc::new(novo);
            true
        });
    }

    fn gravar(&self) -> Result<(), Error> {
        self.gravar_com_marca(true)
    }

    fn gravar_ou_avisar(&self) {
        if let Err(error) = self.gravar() {
            tracing::error!(%error, "o estado não foi gravado; nova tentativa em 30 s");
        }
    }

    fn gravar_com_marca(&self, sessao_aberta: bool) -> Result<(), Error> {
        // A guarda antes da lista: duas gravações ao mesmo tempo não trocam de ordem.
        let mut guarda = trancar(&self.guarda);
        let torrents = trancar(&self.itens)
            .iter()
            .map(|item| item.registro.clone())
            .collect();
        let mut retrato = self.retrato.borrow().as_ref().clone();
        if !sessao_aberta {
            // Fechado, nada mais trafega.
            (retrato.down_rate, retrato.up_rate) = (0, 0);
            for torrent in &mut retrato.torrents {
                (
                    torrent.down_rate,
                    torrent.up_rate,
                    torrent.peers,
                    torrent.eta,
                ) = (0, 0, 0, None);
            }
        }
        // Antes da primeira publicação o retrato está vazio e apagaria o gravado.
        if retrato.serial > 0 {
            guarda.gravar_retrato(&retrato);
        }
        guarda.gravar(&SavedState {
            sessao_aberta,
            config: trancar(&self.ajustes).guardada.clone(),
            torrents,
        })
    }

    /// Publica mesmo se a gravação falhar: a mudança já aconteceu.
    fn gravar_e_publicar(&self) -> Result<(), Error> {
        let resultado = self.gravar();
        self.publicar();
        resultado
    }

    fn com_item<Saida>(
        &self,
        id: Id,
        usar: impl FnOnce(&mut Item) -> Saida,
    ) -> Result<Saida, Error> {
        trancar(&self.itens)
            .iter_mut()
            .find(|item| item.registro.id == id)
            .map(usar)
            .ok_or(Error::NotFound(id))
    }

    async fn adicionar(&self, id: Id, adicao: &AddOptions) -> Result<(), Error> {
        let lido = trancar(&self.previas).get(&id).cloned();
        let (previa, registro) = self
            .com_item(id, |item| {
                (item.previa().cloned(), Some(item.registro.clone()))
            })
            .unwrap_or_default();
        let previa = previa
            .or_else(|| Some(Arc::new(lido.as_ref()?.previa.clone())))
            .ok_or(Error::NotFound(id))?;
        if let Some(registro) = &registro
            && registro.dir.is_some()
        {
            conferir_repetido(registro, &previa, adicao)?;
            return self
                .reaproveitar(id, &previa, lido.as_deref(), adicao)
                .await;
        }

        conferir_escolha(&previa, adicao.files.as_deref())?;
        let dir = destination::pasta_escolhida(&adicao.dir)?;
        let pasta_final = path::destination(&dir, &previa);
        self.recusar_destino_de_outro(&previa, &dir)?;
        let existing = destination::conferir(&dir, &pasta_final, &previa.files)?;
        let ja_existiam = existing.iter().map(|existente| existente.index).collect();
        if !adicao.use_existing {
            destination::recusar_sem_confirmacao(existing)?;
        }

        // Primeiro o registro: se o processo morrer durante a adição, o torrent continua na lista.
        if let Some(torrent) = &lido {
            trancar(&self.guarda).guardar_torrent(torrent)?;
        }
        self.registrar(id, &previa, adicao, dir, ja_existiam)?;
        trancar(&self.previas).remove(&id);
        self.colocar(id).await
    }

    /// O mesmo pedido de novo: nada a fazer, a não ser que o torrent esteja fora da librqbit.
    async fn reaproveitar(
        &self,
        id: Id,
        previa: &Preview,
        lido: Option<&Torrent>,
        adicao: &AddOptions,
    ) -> Result<(), Error> {
        if self.com_item(id, |item| item.punho.is_some())? {
            return Ok(());
        }
        if let Some(torrent) = lido {
            trancar(&self.guarda).guardar_torrent(torrent)?;
        }
        if adicao.use_existing {
            self.confirmar_existentes(id, previa, &adicao.dir)?;
        }
        self.colocar(id).await
    }

    /// Enquanto a librqbit não aceitou o torrent, a confirmação vale também para o que apareceu depois.
    fn confirmar_existentes(&self, id: Id, previa: &Preview, dir: &Path) -> Result<(), Error> {
        let dir = destination::pasta_escolhida(dir)?;
        let pasta_final = path::destination(&dir, previa);
        let mut existing = destination::conferir(&dir, &pasta_final, &previa.files)?;
        self.com_item(id, |item| {
            let registro = &mut item.registro;
            if registro.colocado {
                return;
            }
            existing.retain(|existente| e_da_pessoa(registro, existente.index, existente.vazio));
            registro
                .ja_existiam
                .extend(existing.iter().map(|existente| existente.index));
        })?;
        // Antes de a librqbit escrever: numa queda, "remover apagando" ainda sabe o que era da pessoa.
        self.gravar()
    }

    /// Grava o pedido aceito. Se o disco falhar, a lista volta a ser o que era.
    fn registrar(
        &self,
        id: Id,
        previa: &Preview,
        adicao: &AddOptions,
        dir: PathBuf,
        ja_existiam: Vec<usize>,
    ) -> Result<(), Error> {
        let (posicao, antes) = {
            let mut itens = trancar(&self.itens);
            let posicao = itens.iter().position(|item| item.registro.id == id);
            let mut item = match posicao {
                Some(posicao) => itens.remove(posicao),
                None => Item::novo(id, previa.name.clone()),
            };
            let antes = posicao.map(|posicao| (posicao, item.registro.clone()));
            item.registro.dir = Some(dir);
            item.registro.ja_existiam = ja_existiam;
            item.registro.adicao = None;
            item.registro.intent = if adicao.stopped {
                Intent::PausedByUser
            } else {
                Intent::Run
            };
            item.falha = None;
            item.conhecer(previa.clone());
            item.escolher(adicao.files.clone());
            let new = if adicao.at_top {
                0
            } else {
                posicao.unwrap_or(itens.len())
            };
            itens.insert(new, item);
            (new, antes)
        };
        let Err(error) = self.gravar() else {
            return Ok(());
        };
        let mut itens = trancar(&self.itens);
        let mut item = itens.remove(posicao);
        if let Some((posicao, registro)) = antes {
            item.registro = registro;
            itens.insert(posicao, item);
        }
        Err(error)
    }

    fn recusar_destino_de_outro(&self, previa: &Preview, dir: &Path) -> Result<(), Error> {
        let destination = path::destination(dir, previa);
        // ponytail: uma chamada ao disco por arquivo da lista a cada adição; com centenas de milhares de
        // arquivos, guardar o caminho resolvido em cada item.
        let novos: Vec<_> = previa
            .files
            .iter()
            .map(|arquivo| destination::resolvido(&destination.join(&arquivo.path)))
            .collect();
        for item in trancar(&self.itens).iter() {
            let ocupado = if item.previa().is_some() {
                let dele: Vec<_> = item
                    .caminhos()
                    .iter()
                    .map(|c| destination::resolvido(c))
                    .collect();
                path::conflict(&novos, &dele).map(Path::to_owned)
            } else {
                // Sem a cópia do `.torrent` não há lista de arquivos: o lugar inteiro é dele.
                let novo = destination::resolvido(&dir.join(&previa.name));
                item.lugar()
                    .filter(|lugar| path::overlap(&destination::resolvido(lugar), &novo))
            };
            if let Some(path) = ocupado {
                return Err(Error::DestinationOwned {
                    path,
                    owner: item.registro.id,
                });
            }
        }
        Ok(())
    }

    /// Põe na librqbit um torrent já registrado. A falha fica no item, que aparece "com erro".
    async fn colocar(&self, id: Id) -> Result<(), Error> {
        let resultado = self.tentar_colocar(id).await;
        if resultado.is_err() {
            // O disco não está como ficou no último fechamento, e o mapa de pedaços vale só para aquele estado.
            self.apagar_mapa(id);
        }
        self.com_item(id, |item| {
            item.falha = resultado.as_ref().err().cloned();
        })?;
        resultado
    }

    /// Para quem não pode falhar por causa disto.
    fn apagar_mapa(&self, id: Id) {
        if let Err(error) = trancar(&self.guarda).apagar_mapa(id) {
            tracing::error!(%id, %error, "o mapa de pedaços ficou; use \"Verificar de novo\"");
        }
    }

    async fn tentar_colocar(&self, id: Id) -> Result<(), Error> {
        let torrent = trancar(&self.guarda).torrent(id)?;
        let registro = self.com_item(id, |item| {
            item.conhecer(torrent.previa.clone());
            item.registro.clone()
        })?;
        let dir = registro.dir.as_deref().ok_or_else(falta_escolher)?;
        let dir = destination::pasta_escolhida(dir)?;
        let pasta_final = path::destination(&dir, &torrent.previa);
        if registro.colocado && !pasta_final.is_dir() {
            return Err(Error::Disk(format!(
                "a pasta {} sumiu; devolva a pasta ou crie uma vazia para baixar de novo",
                pasta_final.display()
            )));
        }
        // De novo, porque os arquivos podem ter mudado desde que o torrent entrou na lista.
        let mut existing = destination::conferir(&dir, &pasta_final, &torrent.previa.files)?;
        existing.retain(|existente| e_da_pessoa(&registro, existente.index, existente.vazio));
        destination::recusar_sem_confirmacao(existing)?;
        let punho = self
            .sessao
            .adicionar(&torrent, &pasta_final, registro.files)
            .await?;
        self.com_item(id, |item| {
            item.punho = Some(punho);
            item.registro.colocado = true;
        })?;
        // Já: numa queda antes da próxima gravação, o que foi baixado pareceria arquivo da pessoa.
        if !registro.colocado {
            self.gravar_ou_avisar();
        }
        Ok(())
    }

    /// Esquece na librqbit e põe de novo, o que confere cada pedaço. O item não sai da lista.
    async fn recolocar(&self, id: Id) -> Result<(), Error> {
        // Sem a cópia do `.torrent` não haveria volta: melhor não mexer no que está funcionando.
        trancar(&self.guarda).torrent(id)?;
        let punho = self.com_item(id, |item| {
            item.ler();
            item.falha = None;
            item.conferencia_interrompida = false;
            item.punho.take()
        })?;
        if let Some(punho) = punho {
            self.sessao.esquecer(&punho).await;
        }
        let apagado = trancar(&self.guarda).apagar_mapa(id);
        if let Err(error) = apagado {
            // Com o mapa no lugar a conferência seria só uma amostra, e o resultado poderia ser falso.
            self.com_item(id, |item| item.falha = Some(error.clone()))?;
            return Err(error);
        }
        self.colocar(id).await
    }

    /// Ao abrir: cada torrent volta para onde estava. Quem falha fica "com erro" sem segurar os outros.
    async fn recolocar_todos(self: &Arc<Self>) {
        let ids: Vec<_> = trancar(&self.itens)
            .iter()
            .map(|item| item.registro.id)
            .collect();
        let _vez = self.vez.lock().await;
        // Todos antes do primeiro: quem volta pelo pedido guardado precisa saber de quem é cada arquivo.
        for id in &ids {
            let lido = trancar(&self.guarda).torrent(*id);
            if let Ok(torrent) = lido {
                self.com_item(*id, |item| item.conhecer(torrent.previa))
                    .ok();
            }
        }
        for id in ids {
            if let Err(error) = self.repor(id).await {
                tracing::warn!(%id, %error, "o torrent abriu com erro");
            }
        }
    }

    /// Continua de onde o item parou fora da librqbit: a adição, o pedido guardado ou a busca do magnet.
    async fn repor(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        let tem_pasta = self.com_item(id, |item| item.registro.dir.is_some())?;
        if tem_pasta {
            return self.colocar(id).await;
        }
        let torrent = trancar(&self.guarda).torrent(id);
        let Ok(torrent) = torrent else {
            return self.buscar(id);
        };
        self.com_item(id, |item| item.conhecer(torrent.previa))?;
        self.atender_pedido_guardado(id).await
    }

    async fn atender_pedido_guardado(&self, id: Id) -> Result<(), Error> {
        let Some(adicao) = self.com_item(id, |item| item.registro.adicao.clone())? else {
            return Ok(());
        };
        let resultado = self.adicionar(id, &adicao).await;
        self.com_item(id, |item| {
            item.falha = resultado.as_ref().err().cloned();
        })?;
        resultado
    }

    async fn registrar_magnet(
        self: &Arc<Self>,
        magnet: &str,
        adicao: Option<AddOptions>,
    ) -> Result<Id, Error> {
        let ima = Ima::ler(magnet)?;
        if ima.trackers == 0 && !self.network.dht && !self.network.lsd {
            return Err(Error::Engine(
                "o magnet não traz tracker, e a DHT e a descoberta local estão desligadas: não há como achar pares"
                    .to_owned(),
            ));
        }
        let id = ima.id;
        let _vez = self.vez.lock().await;
        let conhecido = self.com_item(id, |item| {
            if item.previa().is_none() && item.registro.dir.is_none() && adicao.is_some() {
                // Nada foi escrito ainda: vale o último pedido.
                item.registro.adicao.clone_from(&adicao);
            }
            item.previa().is_some()
        });
        match conhecido {
            Ok(true) => {
                if let Some(adicao) = adicao {
                    self.adicionar(id, &adicao).await?;
                }
            }
            Ok(false) => {
                if self.com_item(id, |item| item.falha.is_some())? {
                    self.repor(id).await?;
                }
            }
            Err(_) => {
                let mut item = Item::novo(id, ima.name);
                item.registro.magnet = Some(ima.texto);
                item.registro.adicao = adicao;
                trancar(&self.itens).push(item);
                if let Err(error) = self.gravar() {
                    trancar(&self.itens).pop();
                    return Err(error);
                }
                self.buscar(id)?;
            }
        }
        self.gravar_e_publicar()?;
        Ok(id)
    }

    /// Busca os metadados numa tarefa do motor: fechar o diálogo que pediu não cancela.
    fn buscar(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        self.com_item(id, |item| {
            let Some(magnet) = item.registro.magnet.clone() else {
                let reason = "a cópia do .torrent sumiu; adicione o .torrent de novo";
                let error = Error::Disk(reason.to_owned());
                item.falha = Some(error.clone());
                return Err(error);
            };
            item.falha = None;
            let interno = self.clone();
            let tarefa = tokio::spawn(async move {
                let resultado = interno.sessao.buscar(&magnet).await;
                interno.receber_metadados(id, resultado).await;
            });
            item.busca = Some(Busca(tarefa.abort_handle()));
            Ok(())
        })?
    }

    async fn receber_metadados(&self, id: Id, resultado: Result<Vec<u8>, Error>) {
        let _vez = self.vez.lock().await;
        let esperando = self.com_item(id, |item| item.previa().is_none());
        if esperando != Ok(true) {
            return;
        }
        let guardado = resultado.and_then(|bytes| {
            let torrent = Torrent::ler(bytes, Rules::for_this_system())?;
            trancar(&self.guarda).guardar_torrent(&torrent)?;
            Ok(torrent.previa)
        });
        let atendido = match guardado {
            Ok(previa) => {
                self.com_item(id, |item| item.conhecer(previa)).ok();
                self.atender_pedido_guardado(id).await
            }
            Err(error) => {
                self.com_item(id, |item| item.falha = Some(error.clone()))
                    .ok();
                Err(error)
            }
        };
        if let Err(error) = atendido.and_then(|()| self.gravar()) {
            tracing::warn!(%id, %error, "o magnet trouxe os metadados e parou com erro");
        }
        self.publicar();
    }

    /// `intent` diz quem mandou parar. O enviado é lido antes, porque a librqbit zera o contador.
    async fn parar(&self, id: Id, intent: Intent) -> Result<(), Error> {
        let (punho, condition) = self.com_item(id, |item| {
            item.registro.intent = intent;
            if let Some(adicao) = &mut item.registro.adicao {
                adicao.stopped = true;
            }
            (item.punho.clone(), item.ler().condition)
        })?;
        let Some(punho) = punho else { return Ok(()) };
        if !matches!(condition, Condition::Active | Condition::Checking) {
            return Ok(());
        }
        let resultado = self.sessao.pausar(&punho).await;
        let agora = self.com_item(id, |item| {
            item.conferencia_interrompida = condition == Condition::Checking;
            item.ler().condition
        })?;
        // A conferência pode ter terminado no meio: "já está pausado" não é falha.
        if agora == Condition::Active {
            return resultado;
        }
        Ok(())
    }

    /// Faz rodar quem tem intenção de rodar. Quem está conferindo começa sozinho quando terminar.
    async fn iniciar(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        let (punho, condition) =
            self.com_item(id, |item| (item.punho.clone(), item.ler().condition))?;
        match (punho, condition) {
            (Some(punho), Condition::Paused) => self.sessao.iniciar(&punho).await,
            (Some(_), Condition::Active | Condition::Checking) => Ok(()),
            // Religar pela librqbit pularia a nossa conferência do destino.
            (Some(_), _) => self.recolocar(id).await,
            (None, Condition::NoMetadata) => Ok(()),
            (None, Condition::NoChoice) => Err(falta_escolher()),
            (None, _) => self.repor(id).await,
        }
    }

    async fn fechar(&self, laco: &JoinHandle<()>) -> Result<(), Error> {
        let _vez = self.vez.lock().await;
        laco.abort();
        for item in trancar(&self.itens).iter_mut() {
            item.busca = None;
        }
        self.publicar();
        // Já com os números finais: se o prazo estourar daqui em diante, só a marca fica para trás.
        let gravado = self.gravar();
        self.sessao.fechar().await;
        gravado?;
        match self.confirmar_no_disco().await {
            Ok(()) => self.gravar_com_marca(false)?,
            Err(error) => {
                tracing::warn!(%error, "o disco não confirmou os arquivos; a próxima abertura confere tudo");
            }
        }
        // As tarefas canceladas ainda seguram o `Interno` por um instante: soltar aqui deixa reabrir já.
        trancar(&self.guarda).soltar();
        Ok(())
    }

    /// O mapa de pedaços só fica para quem o disco confirmou. Os outros são conferidos por inteiro
    /// na próxima abertura: num disco que saiu, o mapa conta pedaços que nunca chegaram lá.
    async fn confirmar_no_disco(&self) -> Result<(), Error> {
        let torrents: Vec<_> = trancar(&self.itens)
            .iter_mut()
            .map(|item| {
                let com_erro = item.fatos().0.state() == State::Failed;
                (item.registro.id, item.caminhos(), com_erro)
            })
            .collect();
        let aberto_em = self.aberto_em;
        let sem_confirmacao = tokio::task::spawn_blocking(move || {
            let mut ids = Vec::new();
            for (id, caminhos, com_erro) in torrents {
                let resultado = destination::sincronizar(&caminhos, aberto_em);
                if let Err(error) = &resultado {
                    tracing::warn!(%id, %error, "o disco não confirmou os arquivos do torrent");
                }
                if com_erro || resultado.is_err() {
                    ids.push(id);
                }
            }
            ids
        })
        .await
        .map_err(|error| Error::Disk(error.to_string()))?;
        let guarda = trancar(&self.guarda);
        sem_confirmacao
            .into_iter()
            .try_for_each(|id| guarda.apagar_mapa(id))
    }
}

/// Traz para a lista, parado, o que só a librqbit tem. Acontece quando o nosso estado se perdeu.
fn adotar(pasta_estado: &Path, guarda: &Guarda, torrents: &mut Vec<Registro>) {
    for gravado in rqbit::lista_gravada(pasta_estado) {
        if torrents.iter().any(|registro| registro.id == gravado.id) {
            continue;
        }
        let previa = match guarda.torrent(gravado.id) {
            Ok(torrent) => torrent.previa,
            Err(error) => {
                tracing::error!(id = %gravado.id, %error, "torrent da librqbit ficou fora da lista");
                continue;
            }
        };
        let dir = match previa.root {
            Some(_) => gravado.destination.parent().unwrap_or(&gravado.destination),
            None => &gravado.destination,
        };
        if path::destination(dir, &previa) != gravado.destination {
            tracing::error!(id = %gravado.id, "torrent da librqbit em pasta de outro nome ficou fora da lista");
            continue;
        }
        tracing::warn!(id = %gravado.id, "torrent recuperado da lista da librqbit, parado");
        let mut registro = Item::novo(gravado.id, previa.name).registro;
        registro.dir = Some(dir.to_owned());
        registro.files = gravado.files;
        // Não dá para saber o que já existia: "remover apagando" poupa tudo o que não foi escolhido.
        registro.ja_existiam = previa.files.iter().map(|arquivo| arquivo.index).collect();
        registro.colocado = true;
        registro.intent = Intent::PausedByUser;
        torrents.push(registro);
    }
}

/// Depois que a librqbit aceitou o torrent, os arquivos são dele. Antes, arquivo que a pessoa não
/// confirmou é dela, menos o vazio: a tentativa que falhou no meio deixa alguns, e não há o que perder.
fn e_da_pessoa(registro: &Registro, index: usize, vazio: bool) -> bool {
    !registro.colocado && !vazio && !registro.ja_existiam.contains(&index)
}

/// Devolve o que ficou, com o motivo. Magnet sem destino não tem o que apagar.
fn apagar_do_disco(item: &Item) -> Vec<(PathBuf, String)> {
    let Some(dir) = &item.registro.dir else {
        return Vec::new();
    };
    let (Some(previa), Some(pasta_final)) = (item.previa(), item.destination()) else {
        let reason = "a cópia do .torrent sumiu e não dá para saber quais arquivos são dele";
        return vec![(dir.clone(), reason.to_owned())];
    };
    // Num disco desligado, "não existe" não quer dizer apagado.
    let dir = match destination::pasta_escolhida(dir) {
        Ok(dir) => dir,
        Err(error) => return vec![(pasta_final, error.to_string())],
    };
    let registro = &item.registro;
    let pasta_final = path::destination(&dir, previa);
    let do_torrent = previa.files.iter().filter(|arquivo| {
        let tem_conteudo =
            std::fs::metadata(pasta_final.join(&arquivo.path)).is_ok_and(|dados| dados.len() > 0);
        if e_da_pessoa(registro, arquivo.index, !tem_conteudo) {
            return false;
        }
        let selected = registro
            .files
            .as_ref()
            .is_none_or(|escolha| escolha.contains(&arquivo.index));
        selected || !registro.ja_existiam.contains(&arquivo.index)
    });
    destination::apagar(&dir, &pasta_final, do_torrent, previa.root.is_none())
}

/// Só aceita o pedido que o item da lista já atende.
fn conferir_repetido(
    registro: &Registro,
    previa: &Preview,
    adicao: &AddOptions,
) -> Result<(), Error> {
    conferir_escolha(previa, adicao.files.as_deref())?;
    let dir = destination::pasta_escolhida(&adicao.dir)?;
    let da_lista = registro.files.as_deref();
    if registro.dir.as_ref() == Some(&dir)
        && escolhidos(previa, da_lista).eq(escolhidos(previa, adicao.files.as_deref()))
    {
        return Ok(());
    }
    let onde = path::destination(registro.dir.as_ref().unwrap_or(&dir), previa);
    Err(Error::Engine(format!(
        "\"{}\" já está na lista, em {}, com {} de {} arquivos; este pedido é diferente e não foi atendido",
        previa.name,
        onde.display(),
        escolhidos(previa, da_lista).count(),
        previa.files.len(),
    )))
}

fn conferir_escolha(previa: &Preview, escolhidos: Option<&[usize]>) -> Result<(), Error> {
    let Some(escolhidos) = escolhidos else {
        return Ok(());
    };
    if escolhidos.is_empty() {
        return Err(sem_arquivos());
    }
    let existe = |index: &usize| previa.files.iter().any(|arquivo| arquivo.index == *index);
    match escolhidos.iter().find(|index| !existe(index)) {
        Some(index) => Err(Error::Engine(format!(
            "o torrent não tem o arquivo de índice {index}"
        ))),
        None => Ok(()),
    }
}

/// Devolve a config com a pasta padrão por extenso, porque caminho relativo mudaria de lugar ao reabrir.
fn conferir_config(config: Config, antes: &Config) -> Result<Config, Error> {
    let recusar = |reason: &str| Err(Error::Engine(reason.to_owned()));
    if config.max_downloading == 0 {
        return recusar("o máximo de downloads ao mesmo tempo começa em 1");
    }
    let baixo_demais = |limite: Option<u32>| limite.is_some_and(|bps| bps < rqbit::MENOR_LIMITE);
    if baixo_demais(config.down_limit) || baixo_demais(config.up_limit) {
        return recusar("o menor limite de velocidade é 16 KiB/s; para não limitar, tire o limite");
    }
    if config
        .ratio_target
        .is_some_and(|alvo| !alvo.is_finite() || alvo <= 0.0)
    {
        return recusar("a meta de ratio precisa ser maior que zero");
    }
    // Só quando muda: com o disco externo desligado, trocar o tema ainda precisa funcionar.
    if config.default_dir == antes.default_dir {
        return Ok(config);
    }
    Ok(Config {
        default_dir: destination::pasta_escolhida(&config.default_dir)?,
        ..config
    })
}

fn sem_arquivos() -> Error {
    Error::Engine("escolha pelo menos um arquivo".to_owned())
}

fn falta_escolher() -> Error {
    Error::Engine("escolha antes a pasta e os arquivos deste torrent".to_owned())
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
