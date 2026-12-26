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
    control::{Fetch, Item, selected_files},
    destination,
    rqbit::{self, Magnet, Metadata, RqbitSession, Torrent},
    store::{Record, SavedState, Store, read_capped},
};

const TICK: Duration = Duration::from_millis(500);
const TICKS_BETWEEN_SAVES: u32 = 60;
const CLOSE_TIMEOUT: Duration = Duration::from_secs(5);
/// Há discos que guardam a hora do arquivo com 2 segundos de precisão.
const CLOCK_SLACK: Duration = Duration::from_secs(5);

/// Pasta de estado usada quando ninguém escolhe outra.
///
/// # Errors
/// `Disk` se o sistema não informa a pasta da pessoa.
pub fn default_state_dir() -> Result<PathBuf, Error> {
    directories::ProjectDirs::from("", "", "Seedpace")
        .map(|dirs| dirs.data_dir().to_owned())
        .ok_or_else(|| Error::Disk("não achei a pasta da pessoa; use --state".to_owned()))
}

/// A prévia de um `.torrent` sem abrir o motor. Não escreve nada.
///
/// # Errors
/// `Disk`, `InvalidTorrent` ou `PathRejected`.
pub fn preview_file(path: &Path) -> Result<Preview, Error> {
    Ok(Torrent::parse(read_capped(path)?, Rules::for_this_system())?.preview)
}

/// O torrent que o magnet aponta, sem abrir nada: a janela pergunta antes de pôr na lista.
///
/// # Errors
/// `InvalidTorrent` se não é um magnet com info hash v1.
pub fn magnet_id(magnet: &str) -> Result<Id, Error> {
    Ok(Magnet::parse(magnet)?.id)
}

pub struct Engine {
    inner: Arc<Inner>,
    control_task: JoinHandle<()>,
}

struct Inner {
    session: RqbitSession,
    items: Mutex<Vec<Item>>,
    /// Torrents já lidos por `preview`, à espera de `add`.
    previews: Mutex<HashMap<Id, Arc<Torrent>>>,
    store: Mutex<Store>,
    settings: Mutex<Settings>,
    /// A que está em uso. Trocar a rede nos ajustes só vale ao reabrir.
    network: Network,
    snapshot: watch::Sender<Arc<Snapshot>>,
    /// Uma mudança por vez: duas adições ao mesmo tempo passariam as duas pela conferência do destino,
    /// e uma remoção no meio de uma verificação traria o torrent de volta.
    turn: tokio::sync::Mutex<()>,
    opened_at: SystemTime,
}

#[derive(Clone)]
struct Settings {
    /// A que vai para o disco.
    saved: Config,
    /// A do retrato. Só a rede pode ser diferente: `open` aceita uma que vale só nesta sessão.
    shown: Config,
}

impl Engine {
    /// Abre a sessão guardada em `state_dir` e começa a publicar retratos. Se a sessão anterior
    /// não fechou direito, confere todos os torrents por inteiro.
    /// Sem `network`, usa a guardada; no primeiro uso, a pública com porta sorteada.
    ///
    /// # Errors
    /// `StateInUse` se outro Seedpace usa a pasta; `Disk` se ela não serve; `Engine` se a porta está ocupada.
    pub async fn open(state_dir: &Path, network: Option<Network>) -> Result<Self, Error> {
        let (mut store, state) = Store::open(state_dir)?;
        let crashed = state.as_ref().is_none_or(|state| state.session_open);
        let mut state = state.unwrap_or_else(|| SavedState {
            session_open: true,
            config: Config::new(downloads_dir(), Network::public(0)),
            torrents: Vec::new(),
        });
        adopt(state_dir, &store, &mut state.torrents);
        if crashed {
            rqbit::delete_piece_maps(state_dir)?;
        }
        state.session_open = true;
        store.save(&state)?;
        rqbit::set_list_aside(state_dir)?;

        let config = Config {
            network: network.unwrap_or(state.config.network),
            ..state.config.clone()
        };
        let opened_at = SystemTime::now() - CLOCK_SLACK;
        let session = match RqbitSession::open(state_dir, &config).await {
            Ok(session) => session,
            Err(error) => {
                // Nada foi escrito: a próxima abertura não precisa conferir tudo.
                state.session_open = false;
                store.save(&state)?;
                return Err(error);
            }
        };
        let empty = Snapshot {
            serial: 0,
            torrents: Vec::new(),
            down_rate: 0,
            up_rate: 0,
            config: config.clone(),
        };
        let inner = Arc::new(Inner {
            session,
            items: Mutex::new(state.torrents.into_iter().map(Item::saved).collect()),
            previews: Mutex::default(),
            store: Mutex::new(store),
            network: config.network,
            settings: Mutex::new(Settings {
                saved: state.config,
                shown: config,
            }),
            snapshot: watch::Sender::new(Arc::new(empty)),
            turn: tokio::sync::Mutex::default(),
            opened_at,
        });
        inner.place_all_again().await;
        inner.publish();
        let control_task = tokio::spawn(inner.clone().control());
        Ok(Self {
            inner,
            control_task,
        })
    }

    /// Lê e confere o torrent. Não escreve nada na pasta de destino.
    ///
    /// Magnet entra na lista na hora e só volta quando os metadados chegam. Soltar este futuro
    /// não cancela a busca; quem cancela é `remove`.
    ///
    /// # Errors
    /// `Disk`, `InvalidTorrent`, `PathRejected`, ou `NotFound` se o magnet foi removido.
    pub async fn preview(&self, source: Source) -> Result<Preview, Error> {
        let id = match source {
            Source::File(path) => {
                let torrent = Torrent::parse(read_capped(&path)?, Rules::for_this_system())?;
                let preview = torrent.preview.clone();
                lock(&self.inner.previews).insert(preview.id, Arc::new(torrent));
                return Ok(preview);
            }
            Source::Magnet(magnet) => self.inner.register_magnet(&magnet, None).await?,
            Source::Pending(id) => {
                return self.inner.with_item(id, |item| {
                    item.preview()
                        .map(|preview| preview.as_ref().clone())
                        .ok_or_else(|| {
                            Error::Engine("os metadados do magnet ainda não chegaram".to_owned())
                        })
                })?;
            }
        };
        self.wait_for_metadata(id).await
    }

    /// Põe na lista um torrent que passou por `preview`. Repetir o mesmo pedido não duplica.
    ///
    /// # Errors
    /// `Engine` se o torrent já está na lista com outra pasta ou outros arquivos: o item fica como estava.
    /// `NotFound` sem prévia; `Disk`, `DestinationOwned`, `PathRejected`, `FileLarger` ou
    /// `DestinationOccupied` se o destino não serve. Em todos eles nada é gravado.
    /// Se o destino serve e a librqbit falha, o erro volta e o torrent fica na lista como "com erro".
    /// Repetir o pedido com `use_existing` confirma os arquivos que apareceram depois da falha.
    pub async fn add(&self, id: Id, add_options: AddOptions) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        let result = self.inner.add(id, &add_options).await;
        self.inner.publish();
        result
    }

    /// Põe o magnet na lista e volta na hora. `add_options` vale quando os metadados chegarem, mesmo depois
    /// de reabrir. Se o destino for recusado, o torrent fica "com erro" com o motivo.
    ///
    /// # Errors
    /// `InvalidTorrent` se não é um magnet; `Disk` se a pasta não serve; e, se os metadados já
    /// chegaram antes, os mesmos de `add`.
    pub async fn add_magnet(&self, magnet: String, add_options: AddOptions) -> Result<Id, Error> {
        if add_options.files.as_ref().is_some_and(Vec::is_empty) {
            return Err(no_files());
        }
        let add_options = AddOptions {
            // Caminho relativo mudaria de lugar se o app reabrisse em outra pasta.
            dir: destination::chosen_dir(&add_options.dir)?,
            ..add_options
        };
        self.inner.register_magnet(&magnet, Some(add_options)).await
    }

    /// # Errors
    /// `NotFound`, `Engine` ou `Disk`.
    pub async fn pause(&self, id: Id) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        self.inner.stop(id, Intent::PausedByUser).await?;
        self.inner.save_and_publish()
    }

    /// Quem não tem vaga fica na fila. Também é o "tentar de novo" de quem está com erro.
    ///
    /// # Errors
    /// `NotFound`; `Engine` se falta escolher a pasta; ou o motivo de continuar com erro.
    pub async fn resume(&self, id: Id) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        let rules = self.inner.rules();
        let condition = self.inner.with_item(id, |item| {
            let (facts, _) = item.facts();
            item.record.intent = queue::on_resume(&facts, &rules);
            if let Some(add_options) = &mut item.record.pending_add {
                add_options.stopped = false;
            }
            facts.condition
        })?;
        let result = if condition == Condition::Paused {
            // Iniciar direto passaria do máximo até a fila pausar alguém.
            self.inner.apply_queue().await;
            Ok(())
        } else {
            self.inner.start(id).await
        };
        self.inner.save_and_publish()?;
        result
    }

    /// Tira da lista. Com `delete_files`, apaga só o que é do torrent: arquivo que já estava no
    /// destino e não foi escolhido fica, e também o que espera a confirmação da pessoa. Arquivo maior
    /// que o do torrent fica e volta em `NotDeleted`.
    ///
    /// # Errors
    /// `NotFound`; `Disk` se a lista não pôde ser gravada, e aí nada muda; `NotDeleted` com o que
    /// ficou no disco, e aí o torrent já saiu da lista.
    pub async fn remove(&self, id: Id, delete_files: bool) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        let inner = &self.inner;
        let (position, item) = {
            let mut items = lock(&inner.items);
            let position = items
                .iter()
                .position(|item| item.record.id == id)
                .ok_or(Error::NotFound(id))?;
            (position, items.remove(position))
        };
        // Primeiro a lista: se o processo morrer depois daqui, o torrent não volta para baixar o que foi apagado.
        if let Err(error) = inner.save() {
            lock(&inner.items).insert(position, item);
            return Err(error);
        }
        if let Some(handle) = &item.handle {
            inner.session.forget(handle).await;
        }
        inner.delete_piece_map(id);
        lock(&inner.store).delete_torrent(id);
        inner.publish();
        let remaining = if delete_files {
            delete_from_disk(&item)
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
    pub async fn select_files(&self, id: Id, files: Vec<usize>) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        let handle = self.inner.with_item(id, |item| {
            let preview = item.preview().ok_or_else(choice_missing)?;
            check_selection(preview, Some(&files))?;
            if item.record.dir.is_none() {
                return Err(choice_missing());
            }
            if item.handle.is_some()
                && matches!(
                    item.read().condition,
                    Condition::Checking | Condition::CheckInterrupted
                )
            {
                return Err(Error::Engine(
                    "espere a verificação terminar para mudar os arquivos".to_owned(),
                ));
            }
            Ok(item.handle.clone())
        })??;
        if let Some(handle) = handle {
            self.inner.session.select(&handle, &files).await?;
        }
        self.inner.with_item(id, |item| item.select(Some(files)))?;
        self.inner.save_and_publish()
    }

    /// Confere de novo cada pedaço no disco. Se a pasta sumiu, o torrent fica "com erro" e continua na lista.
    ///
    /// # Errors
    /// `NotFound`; `Engine` se falta escolher a pasta; `Disk` ou `FileLarger` se não deu para conferir.
    pub async fn verify(&self, id: Id) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        self.inner.with_item(id, |item| {
            let has_dir = item.record.dir.is_some();
            has_dir.then_some(()).ok_or_else(choice_missing)
        })??;
        let result = self.inner.place_again(id).await;
        self.inner.save_and_publish()?;
        result
    }

    /// Zero é o topo. Posição além do fim é o fim.
    ///
    /// # Errors
    /// `NotFound` ou `Disk`.
    pub async fn move_in_queue(&self, id: Id, to: u32) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        {
            let mut items = lock(&self.inner.items);
            let from = items
                .iter()
                .position(|item| item.record.id == id)
                .ok_or(Error::NotFound(id))?;
            let item = items.remove(from);
            let to = items.len().min(to as usize);
            items.insert(to, item);
        }
        self.inner.save_and_publish()
    }

    /// Fila, meta e limites valem na hora. A rede vale ao reabrir.
    ///
    /// # Errors
    /// `Engine` ou `Disk` se um valor não serve ou se não deu para gravar. Nos dois casos nada muda.
    pub async fn configure(&self, config: Config) -> Result<(), Error> {
        let _turn = self.inner.turn.lock().await;
        let inner = &self.inner;
        let before = lock(&inner.settings).clone();
        let shown = check_config(config, &before.shown)?;
        let network = if shown.network == before.shown.network {
            // A pessoa não mexeu nela: a que vale só nesta sessão não vai para o disco.
            before.saved.network
        } else {
            shown.network
        };
        let (down, up) = (shown.down_limit, shown.up_limit);
        *lock(&inner.settings) = Settings {
            saved: Config {
                network,
                ..shown.clone()
            },
            shown,
        };
        if let Err(error) = inner.save() {
            *lock(&inner.settings) = before;
            return Err(error);
        }
        inner.session.set_limits(down, up);
        inner.publish();
        Ok(())
    }

    /// Existe em todo estado. Sem os metadados, a lista de arquivos e o mapa vêm vazios.
    ///
    /// # Errors
    /// `NotFound`.
    pub async fn details(&self, id: Id) -> Result<Details, Error> {
        let inner = &self.inner;
        let (saved, magnet) = inner.with_item(id, |item| {
            (item.metadata.clone(), item.record.magnet.clone())
        })?;
        let metadata = saved.or_else(|| {
            let metadata = lock(&inner.store).torrent(id).ok()?.metadata;
            inner
                .with_item(id, |item| item.metadata = Some(metadata.clone()))
                .ok();
            Some(metadata)
        });
        let metadata = metadata.unwrap_or_else(|| Metadata::without_metadata(id, magnet));
        inner.with_item(id, |item| item.details(metadata))
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.inner.snapshot.borrow().clone()
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.inner.snapshot.subscribe()
    }

    /// Para a sessão, espera o disco confirmar o que foi baixado e marca o fechamento como limpo.
    ///
    /// # Errors
    /// `Engine` se não terminar em 5 segundos. A próxima abertura confere tudo.
    pub async fn close(self) -> Result<(), Error> {
        tokio::time::timeout(CLOSE_TIMEOUT, self.inner.close(&self.control_task))
            .await
            .map_err(|_| Error::Engine("a sessão não fechou em 5 segundos".to_owned()))?
    }

    async fn wait_for_metadata(&self, id: Id) -> Result<Preview, Error> {
        let arrived = |snapshot: &Arc<Snapshot>| {
            !snapshot
                .torrents
                .iter()
                .any(|torrent| torrent.id == id && torrent.state == State::FetchingMetadata)
        };
        // O emissor vive no `self`: a espera só termina pela condição.
        self.subscribe().wait_for(arrived).await.ok();
        self.inner.with_item(id, |item| {
            if let Some(preview) = item.preview() {
                return Ok(preview.as_ref().clone());
            }
            Err(item.failure.clone().unwrap_or(Error::NotFound(id)))
        })?
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.control_task.abort();
        // As buscas seguram o `Inner`: sem isto, a trava de instância não seria solta.
        for item in lock(&self.inner.items).iter_mut() {
            item.fetch = None;
        }
    }
}

impl Inner {
    async fn control(self: Arc<Self>) {
        let mut interval = tokio::time::interval(TICK);
        let mut ticks = 0;
        loop {
            interval.tick().await;
            self.publish();
            // Com uma ação da pessoa em andamento, a vez é dela.
            let Ok(_turn) = self.turn.try_lock() else {
                continue;
            };
            self.apply_queue().await;
            ticks += 1;
            if ticks % TICKS_BETWEEN_SAVES == 0 {
                self.save_or_warn();
            }
        }
    }

    /// Todo torrent entra parado na librqbit. Quem deve rodar começa aqui, quando a conferência termina.
    /// Quem chama segura `turn`.
    async fn apply_queue(self: &Arc<Self>) {
        let facts: Vec<_> = lock(&self.items)
            .iter_mut()
            .map(|item| item.facts().0)
            .collect();
        let actions = queue::decide(&facts, &self.rules());
        if actions.is_empty() {
            return;
        }
        for action in actions {
            let result = match action {
                Action::Start(id) => self.start_for_queue(id).await,
                Action::PauseForQueue(id) => self.stop(id, Intent::PausedByQueue).await,
                Action::PauseForTarget(id) => self.stop(id, Intent::PausedByTarget).await,
            };
            if let Err(error) = result {
                tracing::warn!(?action, %error, "queue action failed");
            }
        }
        self.save_or_warn();
    }

    async fn start_for_queue(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        self.with_item(id, |item| {
            if item.record.intent != Intent::SeedWithoutTarget {
                item.record.intent = Intent::Run;
            }
        })?;
        self.start(id).await
    }

    fn rules(&self) -> queue::Rules {
        let settings = lock(&self.settings);
        queue::Rules {
            max_downloading: settings.shown.max_downloading,
            ratio_target: settings.shown.ratio_target,
        }
    }

    /// Só publica quando algo mudou: quem assina não acorda à toa.
    fn publish(&self) {
        let torrents: Vec<_> = lock(&self.items)
            .iter_mut()
            .zip(0..)
            .map(|(item, position)| item.summarize(position))
            .collect();
        let config = lock(&self.settings).shown.clone();
        let store = lock(&self.store);
        self.snapshot.send_if_modified(|current| {
            if current.serial > 0 && current.torrents == torrents && current.config == config {
                return false;
            }
            let states =
                |list: &[Summary]| -> Vec<_> { list.iter().map(|t| (t.id, t.state)).collect() };
            let list_changed = states(&current.torrents) != states(&torrents);
            let new = Snapshot {
                serial: current.serial + 1,
                down_rate: torrents.iter().map(|torrent| torrent.down_rate).sum(),
                up_rate: torrents.iter().map(|torrent| torrent.up_rate).sum(),
                torrents,
                config,
            };
            // Lista e estados vão para o disco na hora, e antes de alguém ser avisado; progresso e
            // velocidade, junto das gravações do estado.
            if list_changed {
                store.save_snapshot(&new);
            }
            *current = Arc::new(new);
            true
        });
    }

    fn save(&self) -> Result<(), Error> {
        self.save_with_mark(true)
    }

    fn save_or_warn(&self) {
        if let Err(error) = self.save() {
            tracing::error!(%error, "state was not saved; retrying in 30 s");
        }
    }

    fn save_with_mark(&self, session_open: bool) -> Result<(), Error> {
        // A guarda antes da lista: duas gravações ao mesmo tempo não trocam de ordem.
        let mut store = lock(&self.store);
        let torrents = lock(&self.items)
            .iter()
            .map(|item| item.record.clone())
            .collect();
        let mut snapshot = self.snapshot.borrow().as_ref().clone();
        if !session_open {
            // Fechado, nada mais trafega.
            (snapshot.down_rate, snapshot.up_rate) = (0, 0);
            for torrent in &mut snapshot.torrents {
                (
                    torrent.down_rate,
                    torrent.up_rate,
                    torrent.peers,
                    torrent.eta,
                ) = (0, 0, 0, None);
            }
        }
        // Antes da primeira publicação o retrato está vazio e apagaria o gravado.
        if snapshot.serial > 0 {
            store.save_snapshot(&snapshot);
        }
        store.save(&SavedState {
            session_open,
            config: lock(&self.settings).saved.clone(),
            torrents,
        })
    }

    /// Publica mesmo se a gravação falhar: a mudança já aconteceu.
    fn save_and_publish(&self) -> Result<(), Error> {
        let result = self.save();
        self.publish();
        result
    }

    fn with_item<Output>(
        &self,
        id: Id,
        action: impl FnOnce(&mut Item) -> Output,
    ) -> Result<Output, Error> {
        lock(&self.items)
            .iter_mut()
            .find(|item| item.record.id == id)
            .map(action)
            .ok_or(Error::NotFound(id))
    }

    async fn add(&self, id: Id, add_options: &AddOptions) -> Result<(), Error> {
        let parsed = lock(&self.previews).get(&id).cloned();
        let (preview, record) = self
            .with_item(id, |item| {
                (item.preview().cloned(), Some(item.record.clone()))
            })
            .unwrap_or_default();
        let preview = preview
            .or_else(|| Some(Arc::new(parsed.as_ref()?.preview.clone())))
            .ok_or(Error::NotFound(id))?;
        if let Some(record) = &record
            && record.dir.is_some()
        {
            check_repeated(record, &preview, add_options)?;
            return self
                .reuse(id, &preview, parsed.as_deref(), add_options)
                .await;
        }

        check_selection(&preview, add_options.files.as_deref())?;
        let dir = destination::chosen_dir(&add_options.dir)?;
        let final_dir = path::destination(&dir, &preview);
        self.reject_owned_destination(&preview, &dir)?;
        let existing = destination::check(&dir, &final_dir, &preview.files)?;
        let preexisting = existing
            .iter()
            .map(|existing_file| existing_file.index)
            .collect();
        if !add_options.use_existing {
            destination::reject_unconfirmed(existing)?;
        }

        // Primeiro o registro: se o processo morrer durante a adição, o torrent continua na lista.
        if let Some(torrent) = &parsed {
            lock(&self.store).store_torrent(torrent)?;
        }
        self.register(id, &preview, add_options, dir, preexisting)?;
        lock(&self.previews).remove(&id);
        self.place(id).await
    }

    /// O mesmo pedido de novo: nada a fazer, a não ser que o torrent esteja fora da librqbit.
    async fn reuse(
        &self,
        id: Id,
        preview: &Preview,
        parsed: Option<&Torrent>,
        add_options: &AddOptions,
    ) -> Result<(), Error> {
        if self.with_item(id, |item| item.handle.is_some())? {
            return Ok(());
        }
        if let Some(torrent) = parsed {
            lock(&self.store).store_torrent(torrent)?;
        }
        if add_options.use_existing {
            self.confirm_existing(id, preview, &add_options.dir)?;
        }
        self.place(id).await
    }

    /// Enquanto a librqbit não aceitou o torrent, a confirmação vale também para o que apareceu depois.
    fn confirm_existing(&self, id: Id, preview: &Preview, dir: &Path) -> Result<(), Error> {
        let dir = destination::chosen_dir(dir)?;
        let final_dir = path::destination(&dir, preview);
        let mut existing = destination::check(&dir, &final_dir, &preview.files)?;
        self.with_item(id, |item| {
            let record = &mut item.record;
            if record.placed {
                return;
            }
            existing.retain(|existing_file| {
                belongs_to_user(record, existing_file.index, existing_file.empty)
            });
            record
                .preexisting
                .extend(existing.iter().map(|existing_file| existing_file.index));
        })?;
        // Antes de a librqbit escrever: numa queda, "remover apagando" ainda sabe o que era da pessoa.
        self.save()
    }

    /// Grava o pedido aceito. Se o disco falhar, a lista volta a ser o que era.
    fn register(
        &self,
        id: Id,
        preview: &Preview,
        add_options: &AddOptions,
        dir: PathBuf,
        preexisting: Vec<usize>,
    ) -> Result<(), Error> {
        let (position, before) = {
            let mut items = lock(&self.items);
            let position = items.iter().position(|item| item.record.id == id);
            let mut item = match position {
                Some(position) => items.remove(position),
                None => Item::new(id, preview.name.clone()),
            };
            let before = position.map(|position| (position, item.record.clone()));
            item.record.dir = Some(dir);
            item.record.preexisting = preexisting;
            item.record.pending_add = None;
            item.record.intent = if add_options.stopped {
                Intent::PausedByUser
            } else {
                Intent::Run
            };
            item.failure = None;
            item.set_preview(preview.clone());
            item.select(add_options.files.clone());
            let new = if add_options.at_top {
                0
            } else {
                position.unwrap_or(items.len())
            };
            items.insert(new, item);
            (new, before)
        };
        let Err(error) = self.save() else {
            return Ok(());
        };
        let mut items = lock(&self.items);
        let mut item = items.remove(position);
        if let Some((position, record)) = before {
            item.record = record;
            items.insert(position, item);
        }
        Err(error)
    }

    fn reject_owned_destination(&self, preview: &Preview, dir: &Path) -> Result<(), Error> {
        let destination = path::destination(dir, preview);
        // ponytail: uma chamada ao disco por arquivo da lista a cada adição; com centenas de milhares de
        // arquivos, guardar o caminho resolvido em cada item.
        let added: Vec<_> = preview
            .files
            .iter()
            .map(|file| destination::resolved(&destination.join(&file.path)))
            .collect();
        for item in lock(&self.items).iter() {
            let taken = if item.preview().is_some() {
                let owned: Vec<_> = item
                    .paths()
                    .iter()
                    .map(|path| destination::resolved(path))
                    .collect();
                path::conflict(&added, &owned).map(Path::to_owned)
            } else {
                // Sem a cópia do `.torrent` não há lista de arquivos: o lugar inteiro é dele.
                let new = destination::resolved(&dir.join(&preview.name));
                item.location()
                    .filter(|location| path::overlap(&destination::resolved(location), &new))
            };
            if let Some(path) = taken {
                return Err(Error::DestinationOwned {
                    path,
                    owner: item.record.id,
                });
            }
        }
        Ok(())
    }

    /// Põe na librqbit um torrent já registrado. A falha fica no item, que aparece "com erro".
    async fn place(&self, id: Id) -> Result<(), Error> {
        let result = self.try_place(id).await;
        if result.is_err() {
            // O disco não está como ficou no último fechamento, e o mapa de pedaços vale só para aquele estado.
            self.delete_piece_map(id);
        }
        self.with_item(id, |item| {
            item.failure = result.as_ref().err().cloned();
        })?;
        result
    }

    /// Para quem não pode falhar por causa disto.
    fn delete_piece_map(&self, id: Id) {
        if let Err(error) = lock(&self.store).delete_piece_map(id) {
            tracing::error!(%id, %error, "piece map could not be deleted; use \"Verificar de novo\"");
        }
    }

    async fn try_place(&self, id: Id) -> Result<(), Error> {
        let torrent = lock(&self.store).torrent(id)?;
        let record = self.with_item(id, |item| {
            item.set_preview(torrent.preview.clone());
            item.record.clone()
        })?;
        let dir = record.dir.as_deref().ok_or_else(choice_missing)?;
        let dir = destination::chosen_dir(dir)?;
        let final_dir = path::destination(&dir, &torrent.preview);
        if record.placed && !final_dir.is_dir() {
            return Err(Error::Disk(format!(
                "a pasta {} sumiu; devolva a pasta ou crie uma vazia para baixar de novo",
                final_dir.display()
            )));
        }
        // De novo, porque os arquivos podem ter mudado desde que o torrent entrou na lista.
        let mut existing = destination::check(&dir, &final_dir, &torrent.preview.files)?;
        existing.retain(|existing_file| {
            belongs_to_user(&record, existing_file.index, existing_file.empty)
        });
        destination::reject_unconfirmed(existing)?;
        let handle = self.session.add(&torrent, &final_dir, record.files).await?;
        self.with_item(id, |item| {
            item.handle = Some(handle);
            item.record.placed = true;
        })?;
        // Já: numa queda antes da próxima gravação, o que foi baixado pareceria arquivo da pessoa.
        if !record.placed {
            self.save_or_warn();
        }
        Ok(())
    }

    /// Esquece na librqbit e põe de novo, o que confere cada pedaço. O item não sai da lista.
    async fn place_again(&self, id: Id) -> Result<(), Error> {
        // Sem a cópia do `.torrent` não haveria volta: melhor não mexer no que está funcionando.
        lock(&self.store).torrent(id)?;
        let handle = self.with_item(id, |item| {
            item.read();
            item.failure = None;
            item.check_interrupted = false;
            item.handle.take()
        })?;
        if let Some(handle) = handle {
            self.session.forget(&handle).await;
        }
        let deleted = lock(&self.store).delete_piece_map(id);
        if let Err(error) = deleted {
            // Com o mapa no lugar a conferência seria só uma amostra, e o resultado poderia ser falso.
            self.with_item(id, |item| item.failure = Some(error.clone()))?;
            return Err(error);
        }
        self.place(id).await
    }

    /// Ao abrir: cada torrent volta para onde estava. Quem falha fica "com erro" sem segurar os outros.
    async fn place_all_again(self: &Arc<Self>) {
        let ids: Vec<_> = lock(&self.items)
            .iter()
            .map(|item| item.record.id)
            .collect();
        let _turn = self.turn.lock().await;
        // Todos antes do primeiro: quem volta pelo pedido guardado precisa saber de quem é cada arquivo.
        for id in &ids {
            let parsed = lock(&self.store).torrent(*id);
            if let Ok(torrent) = parsed {
                self.with_item(*id, |item| item.set_preview(torrent.preview))
                    .ok();
            }
        }
        for id in ids {
            if let Err(error) = self.restore(id).await {
                tracing::warn!(%id, %error, "torrent opened with an error");
            }
        }
    }

    /// Continua de onde o item parou fora da librqbit: a adição, o pedido guardado ou a busca do magnet.
    async fn restore(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        let has_dir = self.with_item(id, |item| item.record.dir.is_some())?;
        if has_dir {
            return self.place(id).await;
        }
        let torrent = lock(&self.store).torrent(id);
        let Ok(torrent) = torrent else {
            return self.fetch_metadata(id);
        };
        self.with_item(id, |item| item.set_preview(torrent.preview))?;
        self.apply_pending_add(id).await
    }

    async fn apply_pending_add(&self, id: Id) -> Result<(), Error> {
        let Some(add_options) = self.with_item(id, |item| item.record.pending_add.clone())? else {
            return Ok(());
        };
        let result = self.add(id, &add_options).await;
        self.with_item(id, |item| {
            item.failure = result.as_ref().err().cloned();
        })?;
        result
    }

    async fn register_magnet(
        self: &Arc<Self>,
        magnet: &str,
        add_options: Option<AddOptions>,
    ) -> Result<Id, Error> {
        let parsed = Magnet::parse(magnet)?;
        if parsed.trackers == 0 && !self.network.dht && !self.network.lsd {
            return Err(Error::Engine(
                "o magnet não traz tracker, e a DHT e a descoberta local estão desligadas: não há como achar pares"
                    .to_owned(),
            ));
        }
        let id = parsed.id;
        let _turn = self.turn.lock().await;
        let known = self.with_item(id, |item| {
            if item.preview().is_none() && item.record.dir.is_none() && add_options.is_some() {
                // Nada foi escrito ainda: vale o último pedido.
                item.record.pending_add.clone_from(&add_options);
            }
            item.preview().is_some()
        });
        match known {
            Ok(true) => {
                if let Some(add_options) = add_options {
                    self.add(id, &add_options).await?;
                }
            }
            Ok(false) => {
                if self.with_item(id, |item| item.failure.is_some())? {
                    self.restore(id).await?;
                }
            }
            Err(_) => {
                let mut item = Item::new(id, parsed.name);
                item.record.magnet = Some(parsed.text);
                item.record.pending_add = add_options;
                lock(&self.items).push(item);
                if let Err(error) = self.save() {
                    lock(&self.items).pop();
                    return Err(error);
                }
                self.fetch_metadata(id)?;
            }
        }
        self.save_and_publish()?;
        Ok(id)
    }

    /// Busca os metadados numa tarefa do motor: fechar o diálogo que pediu não cancela.
    fn fetch_metadata(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        self.with_item(id, |item| {
            let Some(magnet) = item.record.magnet.clone() else {
                let reason = "a cópia do .torrent sumiu; adicione o .torrent de novo";
                let error = Error::Disk(reason.to_owned());
                item.failure = Some(error.clone());
                return Err(error);
            };
            item.failure = None;
            let inner = self.clone();
            let task = tokio::spawn(async move {
                let result = inner.session.fetch_metadata(&magnet).await;
                inner.receive_metadata(id, result).await;
            });
            item.fetch = Some(Fetch(task.abort_handle()));
            Ok(())
        })?
    }

    async fn receive_metadata(&self, id: Id, result: Result<Vec<u8>, Error>) {
        let _turn = self.turn.lock().await;
        let waiting = self.with_item(id, |item| item.preview().is_none());
        if waiting != Ok(true) {
            return;
        }
        let saved = result.and_then(|bytes| {
            let torrent = Torrent::parse(bytes, Rules::for_this_system())?;
            lock(&self.store).store_torrent(&torrent)?;
            Ok(torrent.preview)
        });
        let handled = match saved {
            Ok(preview) => {
                self.with_item(id, |item| item.set_preview(preview)).ok();
                self.apply_pending_add(id).await
            }
            Err(error) => {
                self.with_item(id, |item| item.failure = Some(error.clone()))
                    .ok();
                Err(error)
            }
        };
        if let Err(error) = handled.and_then(|()| self.save()) {
            tracing::warn!(%id, %error, "magnet fetched its metadata and stopped with an error");
        }
        self.publish();
    }

    /// `intent` diz quem mandou parar. O enviado é lido antes, porque a librqbit zera o contador.
    async fn stop(&self, id: Id, intent: Intent) -> Result<(), Error> {
        let (handle, condition) = self.with_item(id, |item| {
            item.record.intent = intent;
            if let Some(add_options) = &mut item.record.pending_add {
                add_options.stopped = true;
            }
            (item.handle.clone(), item.read().condition)
        })?;
        let Some(handle) = handle else { return Ok(()) };
        if !matches!(condition, Condition::Active | Condition::Checking) {
            return Ok(());
        }
        let result = self.session.pause(&handle).await;
        let now = self.with_item(id, |item| {
            item.check_interrupted = condition == Condition::Checking;
            item.read().condition
        })?;
        // A conferência pode ter terminado no meio: "já está pausado" não é falha.
        if now == Condition::Active {
            return result;
        }
        Ok(())
    }

    /// Faz rodar quem tem intenção de rodar. Quem está conferindo começa sozinho quando terminar.
    async fn start(self: &Arc<Self>, id: Id) -> Result<(), Error> {
        let (handle, condition) =
            self.with_item(id, |item| (item.handle.clone(), item.read().condition))?;
        match (handle, condition) {
            (Some(handle), Condition::Paused) => self.session.start(&handle).await,
            (Some(_), Condition::Active | Condition::Checking) => Ok(()),
            // Religar pela librqbit pularia a nossa conferência do destino.
            (Some(_), _) => self.place_again(id).await,
            (None, Condition::NoMetadata) => Ok(()),
            (None, Condition::NoChoice) => Err(choice_missing()),
            (None, _) => self.restore(id).await,
        }
    }

    async fn close(&self, control_task: &JoinHandle<()>) -> Result<(), Error> {
        let _turn = self.turn.lock().await;
        control_task.abort();
        for item in lock(&self.items).iter_mut() {
            item.fetch = None;
        }
        self.publish();
        // Já com os números finais: se o prazo estourar daqui em diante, só a marca fica para trás.
        let saved = self.save();
        self.session.close().await;
        saved?;
        match self.confirm_on_disk().await {
            Ok(()) => self.save_with_mark(false)?,
            Err(error) => {
                tracing::warn!(%error, "disk did not confirm the files; the next start checks everything");
            }
        }
        // As tarefas canceladas ainda seguram o `Inner` por um instante: soltar aqui deixa reabrir já.
        lock(&self.store).release();
        Ok(())
    }

    /// O mapa de pedaços só fica para quem o disco confirmou. Os outros são conferidos por inteiro
    /// na próxima abertura: num disco que saiu, o mapa conta pedaços que nunca chegaram lá.
    async fn confirm_on_disk(&self) -> Result<(), Error> {
        let torrents: Vec<_> = lock(&self.items)
            .iter_mut()
            .map(|item| {
                let failed = item.facts().0.state() == State::Failed;
                (item.record.id, item.paths(), failed)
            })
            .collect();
        let opened_at = self.opened_at;
        let unconfirmed = tokio::task::spawn_blocking(move || {
            let mut ids = Vec::new();
            for (id, paths, failed) in torrents {
                let result = destination::sync_files(&paths, opened_at);
                if let Err(error) = &result {
                    tracing::warn!(%id, %error, "disk did not confirm the files of the torrent");
                }
                if failed || result.is_err() {
                    ids.push(id);
                }
            }
            ids
        })
        .await
        .map_err(|error| Error::Disk(error.to_string()))?;
        let store = lock(&self.store);
        unconfirmed
            .into_iter()
            .try_for_each(|id| store.delete_piece_map(id))
    }
}

/// Traz para a lista, parado, o que só a librqbit tem. Acontece quando o nosso estado se perdeu.
fn adopt(state_dir: &Path, store: &Store, torrents: &mut Vec<Record>) {
    for saved in rqbit::persisted_list(state_dir) {
        if torrents.iter().any(|record| record.id == saved.id) {
            continue;
        }
        let preview = match store.torrent(saved.id) {
            Ok(torrent) => torrent.preview,
            Err(error) => {
                tracing::error!(id = %saved.id, %error, "librqbit torrent left out of the list");
                continue;
            }
        };
        let dir = match preview.root {
            Some(_) => saved.destination.parent().unwrap_or(&saved.destination),
            None => &saved.destination,
        };
        if path::destination(dir, &preview) != saved.destination {
            tracing::error!(id = %saved.id, "librqbit torrent in a folder with another name left out of the list");
            continue;
        }
        tracing::warn!(id = %saved.id, "torrent recovered from the librqbit list, stopped");
        let mut record = Item::new(saved.id, preview.name).record;
        record.dir = Some(dir.to_owned());
        record.files = saved.files;
        // Não dá para saber o que já existia: "remover apagando" poupa tudo o que não foi escolhido.
        record.preexisting = preview.files.iter().map(|file| file.index).collect();
        record.placed = true;
        record.intent = Intent::PausedByUser;
        torrents.push(record);
    }
}

/// Depois que a librqbit aceitou o torrent, os arquivos são dele. Antes, arquivo que a pessoa não
/// confirmou é dela, menos o vazio: a tentativa que falhou no meio deixa alguns, e não há o que perder.
fn belongs_to_user(record: &Record, index: usize, empty: bool) -> bool {
    !record.placed && !empty && !record.preexisting.contains(&index)
}

/// Devolve o que ficou, com o motivo. Magnet sem destino não tem o que apagar.
fn delete_from_disk(item: &Item) -> Vec<(PathBuf, String)> {
    let Some(dir) = &item.record.dir else {
        return Vec::new();
    };
    let (Some(preview), Some(final_dir)) = (item.preview(), item.destination()) else {
        let reason = "a cópia do .torrent sumiu e não dá para saber quais arquivos são dele";
        return vec![(dir.clone(), reason.to_owned())];
    };
    // Num disco desligado, "não existe" não quer dizer apagado.
    let dir = match destination::chosen_dir(dir) {
        Ok(dir) => dir,
        Err(error) => return vec![(final_dir, error.to_string())],
    };
    let record = &item.record;
    let final_dir = path::destination(&dir, preview);
    let torrent_files = preview.files.iter().filter(|file| {
        let has_content = std::fs::metadata(final_dir.join(&file.path))
            .is_ok_and(|file_metadata| file_metadata.len() > 0);
        if belongs_to_user(record, file.index, !has_content) {
            return false;
        }
        let selected = record
            .files
            .as_ref()
            .is_none_or(|selection| selection.contains(&file.index));
        selected || !record.preexisting.contains(&file.index)
    });
    destination::delete(&dir, &final_dir, torrent_files, preview.root.is_none())
}

/// Só aceita o pedido que o item da lista já atende.
fn check_repeated(
    record: &Record,
    preview: &Preview,
    add_options: &AddOptions,
) -> Result<(), Error> {
    check_selection(preview, add_options.files.as_deref())?;
    let dir = destination::chosen_dir(&add_options.dir)?;
    let from_list = record.files.as_deref();
    if record.dir.as_ref() == Some(&dir)
        && selected_files(preview, from_list)
            .eq(selected_files(preview, add_options.files.as_deref()))
    {
        return Ok(());
    }
    let current_dir = path::destination(record.dir.as_ref().unwrap_or(&dir), preview);
    Err(Error::Engine(format!(
        "\"{}\" já está na lista, em {}, com {} de {} arquivos; este pedido é diferente e não foi atendido",
        preview.name,
        current_dir.display(),
        selected_files(preview, from_list).count(),
        preview.files.len(),
    )))
}

fn check_selection(preview: &Preview, selected_files: Option<&[usize]>) -> Result<(), Error> {
    let Some(selected_files) = selected_files else {
        return Ok(());
    };
    if selected_files.is_empty() {
        return Err(no_files());
    }
    let exists = |index: &usize| preview.files.iter().any(|file| file.index == *index);
    match selected_files.iter().find(|index| !exists(index)) {
        Some(index) => Err(Error::Engine(format!(
            "o torrent não tem o arquivo de índice {index}"
        ))),
        None => Ok(()),
    }
}

/// Devolve a config com a pasta padrão por extenso, porque caminho relativo mudaria de lugar ao reabrir.
fn check_config(config: Config, before: &Config) -> Result<Config, Error> {
    let reject = |reason: &str| Err(Error::Engine(reason.to_owned()));
    if config.max_downloading == 0 {
        return reject("o máximo de downloads ao mesmo tempo começa em 1");
    }
    let too_low = |limit: Option<u32>| limit.is_some_and(|bps| bps < rqbit::MIN_LIMIT);
    if too_low(config.down_limit) || too_low(config.up_limit) {
        return reject("o menor limite de velocidade é 16 KiB/s; para não limitar, tire o limite");
    }
    if config
        .ratio_target
        .is_some_and(|target| !target.is_finite() || target <= 0.0)
    {
        return reject("a meta de ratio precisa ser maior que zero");
    }
    // Só quando muda: com o disco externo desligado, trocar o tema ainda precisa funcionar.
    if config.default_dir == before.default_dir {
        return Ok(config);
    }
    Ok(Config {
        default_dir: destination::chosen_dir(&config.default_dir)?,
        ..config
    })
}

fn no_files() -> Error {
    Error::Engine("escolha pelo menos um arquivo".to_owned())
}

fn choice_missing() -> Error {
    Error::Engine("escolha antes a pasta e os arquivos deste torrent".to_owned())
}

fn downloads_dir() -> PathBuf {
    directories::UserDirs::new()
        .map(|user| {
            user.download_dir()
                .unwrap_or_else(|| user.home_dir())
                .to_owned()
        })
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Pânico em outra thread não corrompe estes dados: cada trecho travado só lê ou troca um valor inteiro.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
