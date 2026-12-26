//! Liga a tela ao motor: cada pedido vira uma ação, e as respostas esperam o próximo quadro.

use std::{
    path::Path,
    sync::{Arc, OnceLock, mpsc},
    time::Duration,
};

use eframe::egui::Context;
use seedpace_core::{Details, Error, Id, Preview, Snapshot, Source};
use seedpace_engine::{Engine, magnet_id};
use seedpace_ui::{FrameData, Preexisting, Request};
use tokio::{
    runtime::Handle,
    sync::{mpsc as queue, watch},
    task::JoinHandle,
};

const DETAILS_INTERVAL: Duration = Duration::from_millis(500);
const MAX_NOTICES: usize = 20;
const ACTIONS_DEADLINE: Duration = Duration::from_secs(5);

enum Action {
    Request(Request),
    /// Cancelar a busca e tirar da lista o magnet que só entrou por causa dela.
    Abandon(JoinHandle<()>, Option<Id>),
}

enum Event {
    /// Com o número da busca: resposta de busca antiga não vale.
    Preview(u64, Result<Preview, Error>),
    Reply(Result<(), Error>),
    Preexisting(Preexisting),
    Details(Box<(Id, Details)>),
    Notice(String),
}

struct Lookup {
    source: Source,
    task: JoinHandle<()>,
    /// Só o magnet que ainda não estava na lista sai dela se a pessoa desistir.
    new_id: Option<Id>,
}

/// Manda o que aconteceu para a janela e a acorda.
#[derive(Clone)]
struct Mailbox {
    events: mpsc::Sender<Event>,
    window: Arc<OnceLock<Context>>,
}

impl Mailbox {
    fn send(&self, event: Event) {
        // A janela fechando não lê mais nada.
        if self.events.send(event).is_ok()
            && let Some(window) = self.window.get()
        {
            window.request_repaint();
        }
    }
}

pub struct Bridge {
    engine: Arc<Engine>,
    runtime: Handle,
    mailbox: Mailbox,
    events: mpsc::Receiver<Event>,
    actions: queue::UnboundedSender<Action>,
    actions_task: JoinHandle<()>,
    target: watch::Sender<Option<Id>>,
    details_task: JoinHandle<()>,
    lookup: Option<Lookup>,
    lookups: u64,
    preview: Option<Result<Preview, Error>>,
    reply: Option<Result<(), Error>>,
    preexisting: Option<Preexisting>,
    details: Option<(Id, Details)>,
    notices: Vec<String>,
}

impl Bridge {
    pub fn new(engine: Engine, runtime: &Handle) -> Self {
        let engine = Arc::new(engine);
        let (sender, events) = mpsc::channel();
        let mailbox = Mailbox {
            events: sender,
            window: Arc::default(),
        };
        let (actions, pending_actions) = queue::unbounded_channel();
        let (target, selected) = watch::channel(None);
        Self {
            actions_task: runtime.spawn(run_actions(
                engine.clone(),
                pending_actions,
                mailbox.clone(),
            )),
            details_task: runtime.spawn(follow_details(engine.clone(), selected, mailbox.clone())),
            engine,
            runtime: runtime.clone(),
            mailbox,
            events,
            actions,
            target,
            lookup: None,
            lookups: 0,
            preview: None,
            reply: None,
            preexisting: None,
            details: None,
            notices: Vec::new(),
        }
    }

    /// Daqui em diante, retrato novo e resposta redesenham a janela. Nada mais a acorda.
    pub fn connect(&self, window: &Context) {
        if self.mailbox.window.set(window.clone()).is_err() {
            return;
        }
        let (window, mut snapshots) = (window.clone(), self.engine.subscribe());
        self.runtime.spawn(async move {
            while snapshots.changed().await.is_ok() {
                window.request_repaint();
            }
        });
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.engine.snapshot()
    }

    pub fn receive(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Preview(lookup, preview) if lookup == self.lookups => {
                    self.preview = Some(preview)
                }
                Event::Preview(..) => {}
                Event::Reply(reply) => self.reply = Some(reply),
                Event::Preexisting(preexisting) => self.preexisting = Some(preexisting),
                Event::Details(details) => self.details = Some(*details),
                Event::Notice(notice) => {
                    self.notices.push(notice);
                    let excess = self.notices.len().saturating_sub(MAX_NOTICES);
                    self.notices.drain(..excess);
                }
            }
        }
    }

    pub fn frame_data<'a>(&'a self, snapshot: &'a Snapshot) -> FrameData<'a> {
        FrameData {
            snapshot,
            details: self.details.as_ref(),
            preview: self.preview.as_ref(),
            reply: self.reply.as_ref(),
            preexisting: self.preexisting.as_ref(),
            notices: &self.notices,
        }
    }

    /// Volta na hora. Os pedidos que precisam da janela do sistema ficam com quem tem a janela.
    pub fn request(&mut self, request: Request) {
        match request {
            Request::Preview(source) => self.look_up(source),
            Request::Abandon(source) => self.abandon(&source),
            Request::ShowDetails(target) => {
                self.target.send_replace(target);
            }
            Request::ClearNotices => self.notices.clear(),
            // Resolvidos pela janela.
            Request::PickFolder | Request::PickTorrents | Request::OpenFolder(_) => {}
            request => {
                match request {
                    Request::Add(..) | Request::Configure(_) => self.reply = None,
                    Request::CheckRemoval(_) => self.preexisting = None,
                    _ => {}
                }
                // O receptor só some depois de `close`.
                self.actions.send(Action::Request(request)).ok();
            }
        }
    }

    pub fn notify(&mut self, notice: String) {
        self.mailbox.send(Event::Notice(notice));
    }

    fn look_up(&mut self, source: Source) {
        // Soltar o futuro não cancela a busca do magnet: quem cancela é `Abandon`.
        if let Some(previous) = self.lookup.take() {
            previous.task.abort();
        }
        self.preview = None;
        self.lookups += 1;
        let new_id = match &source {
            Source::Magnet(magnet) => magnet_id(magnet)
                .ok()
                .filter(|id| !self.snapshot().torrents.iter().any(|t| t.id == *id)),
            _ => None,
        };
        let (engine, mailbox, number) = (self.engine.clone(), self.mailbox.clone(), self.lookups);
        let requested = source.clone();
        let task = self.runtime.spawn(async move {
            let preview = engine.preview(requested).await;
            mailbox.send(Event::Preview(number, preview));
        });
        self.lookup = Some(Lookup {
            source,
            task,
            new_id,
        });
    }

    fn abandon(&mut self, source: &Source) {
        let Some(lookup) = self.lookup.take_if(|lookup| lookup.source == *source) else {
            return;
        };
        lookup.task.abort();
        self.actions
            .send(Action::Abandon(lookup.task, lookup.new_id))
            .ok();
    }

    /// Termina o que está em andamento e fecha o motor do jeito limpo.
    ///
    /// # Errors
    /// `Engine` se uma ação não terminar ou se o motor não fechar a tempo.
    pub async fn close(self) -> Result<(), Error> {
        let Self {
            engine,
            actions,
            actions_task,
            details_task,
            lookup,
            ..
        } = self;
        drop(actions);
        let unfinished = [Some(details_task), lookup.map(|lookup| lookup.task)];
        for task in unfinished.into_iter().flatten() {
            task.abort();
            // Só esperando ela larga o motor.
            task.await.ok();
        }
        tokio::time::timeout(ACTIONS_DEADLINE, actions_task)
            .await
            .map_err(|_| Error::Engine("uma ação não terminou a tempo".to_owned()))?
            .map_err(|error| Error::Engine(error.to_string()))?;
        Arc::into_inner(engine)
            .ok_or_else(|| Error::Engine("o motor ainda estava em uso".to_owned()))?
            .close()
            .await
    }
}

/// Uma ação por vez, na ordem em que foram pedidas.
async fn run_actions(
    engine: Arc<Engine>,
    mut pending_actions: queue::UnboundedReceiver<Action>,
    mailbox: Mailbox,
) {
    while let Some(action) = pending_actions.recv().await {
        match action {
            Action::Request(request) => perform(&engine, request, &mailbox).await,
            Action::Abandon(lookup, new_id) => {
                lookup.await.ok();
                let Some(id) = new_id else { continue };
                match engine.remove(id, false).await {
                    // Cancelado antes de chegar à lista.
                    Ok(()) | Err(Error::NotFound(_)) => {}
                    Err(error) => mailbox.send(Event::Notice(error.to_string())),
                }
            }
        }
    }
}

async fn perform(engine: &Engine, request: Request, mailbox: &Mailbox) {
    let (id, result) = match request {
        Request::Add(id, add_options) => {
            let reply = engine.add(id, add_options).await;
            return mailbox.send(Event::Reply(reply));
        }
        Request::Configure(config) => {
            let reply = engine.configure(config).await;
            return mailbox.send(Event::Reply(reply));
        }
        Request::CheckRemoval(ids) => {
            let preexisting = find_preexisting(engine, &ids).await;
            return mailbox.send(Event::Preexisting(preexisting));
        }
        Request::Pause(id) => (id, engine.pause(id).await),
        Request::Resume(id) => (id, engine.resume(id).await),
        Request::Verify(id) => (id, engine.verify(id).await),
        Request::MoveInQueue(id, to) => (id, engine.move_in_queue(id, to).await),
        Request::SelectFiles(id, files) => {
            let result = engine.select_files(id, files).await;
            // Sem esperar o ciclo, para a caixa marcada não voltar atrás por um instante.
            if let Ok(details) = engine.details(id).await {
                mailbox.send(Event::Details(Box::new((id, details))));
            }
            (id, result)
        }
        Request::Remove(id, erase) => {
            // O nome é lido antes: depois de remover ele não está mais na lista.
            let name = name(engine, id);
            if let Err(error) = engine.remove(id, erase).await {
                mailbox.send(Event::Notice(format!("{name}: {error}")));
            }
            return;
        }
        // `Bridge::request` já resolveu o resto.
        _ => return,
    };
    if let Err(error) = result {
        mailbox.send(Event::Notice(format!("{}: {error}", name(engine, id))));
    }
}

fn name(engine: &Engine, id: Id) -> String {
    let snapshot = engine.snapshot();
    let torrent = snapshot.torrents.iter().find(|torrent| torrent.id == id);
    torrent.map_or_else(|| id.to_string(), |torrent| torrent.name.clone())
}

/// Dos arquivos que já estavam na pasta, "remover apagando" leva os escolhidos e deixa os outros.
// ponytail: não prevê arquivo que cresceu depois de baixado nem adição que falhou no meio; o motor
// não apaga nenhum dos dois e avisa o primeiro. Para listar antes, o motor teria de simular a remoção.
async fn find_preexisting(engine: &Engine, ids: &[Id]) -> Preexisting {
    let snapshot = engine.snapshot();
    let mut preexisting = Preexisting::default();
    for torrent in snapshot.torrents.iter().filter(|t| ids.contains(&t.id)) {
        // Só falha se o torrent saiu da lista, e aí não há o que apagar.
        let Ok(details) = engine.details(torrent.id).await else {
            continue;
        };
        for file in details.files.iter().filter(|a| a.preexisting) {
            let list = if file.selected {
                &mut preexisting.erased
            } else {
                &mut preexisting.kept
            };
            list.push(torrent.dir.join(&file.path));
        }
    }
    preexisting
}

/// Lê o detalhe do selecionado e só avisa a janela quando ele muda.
async fn follow_details(
    engine: Arc<Engine>,
    mut target: watch::Receiver<Option<Id>>,
    mailbox: Mailbox,
) {
    let mut clock = tokio::time::interval(DETAILS_INTERVAL);
    let mut last = None;
    loop {
        tokio::select! {
            changed = target.changed() => if changed.is_err() { return },
            _ = clock.tick() => {}
        }
        let Some(id) = *target.borrow_and_update() else {
            continue;
        };
        let current = engine.details(id).await.ok().map(|details| (id, details));
        if current == last {
            continue;
        }
        last.clone_from(&current);
        if let Some(details) = current {
            mailbox.send(Event::Details(Box::new(details)));
        }
    }
}

/// Argumento ou texto colado: magnet ou caminho de `.torrent`.
pub fn parse_source(text: &str) -> Source {
    let magnet = text
        .get(..7)
        .is_some_and(|start| start.eq_ignore_ascii_case("magnet:"));
    if magnet {
        return Source::Magnet(text.to_owned());
    }
    Source::File(Path::new(text).to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use seedpace_core::{AddOptions, Network, State};
    use tokio::runtime::Runtime;

    use super::*;

    const PORT: u16 = 4258;

    fn wait_for(bridge: &mut Bridge, what: &str, ready: impl Fn(&Bridge) -> bool) {
        for _ in 0..600 {
            bridge.receive();
            if ready(bridge) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!(
            "did not happen: {what}; notices: {:?}; preview: {:?}; list: {:?}",
            bridge.notices,
            bridge.preview,
            bridge.snapshot().torrents
        );
    }

    #[test]
    fn magnet_and_argument_are_recognized() {
        assert!(matches!(
            parse_source("MAGNET:?xt=urn:btih:00"),
            Source::Magnet(_)
        ));
        assert!(matches!(parse_source("magnet.torrent"), Source::File(_)));
        assert!(matches!(parse_source("çãé"), Source::File(_)));
    }

    #[test]
    fn requests_reach_the_engine_and_what_the_person_had_stays()
    -> Result<(), Box<dyn std::error::Error>> {
        let mac_tmp = Path::new("/private/tmp");
        let base = if mac_tmp.is_dir() {
            mac_tmp.to_owned()
        } else {
            std::env::temp_dir()
        };
        let temporary = tempfile::Builder::new()
            .prefix("seedpace-")
            .tempdir_in(base)?;
        let root = seedpace_engine::real_path(temporary.path())?;
        let destination = root.join("destination");
        let source_dir = root.join("fotos");
        fs::create_dir_all(destination.join("fotos"))?;
        fs::create_dir_all(&source_dir)?;
        fs::write(source_dir.join("a.bin"), vec![1; 40_000])?;
        fs::write(source_dir.join("b.bin"), vec![2; 40_000])?;
        // Já está no destino antes do torrent, e não vai ser escolhido.
        fs::write(destination.join("fotos/b.bin"), b"meu")?;
        // Este também já estava, e vai ser escolhido: "remover apagando" o leva junto.
        fs::write(source_dir.join("c.bin"), vec![3; 40_000])?;
        fs::write(destination.join("fotos/c.bin"), vec![3; 40_000])?;

        let runtime = Runtime::new()?;
        let torrent = root.join("fotos.torrent");
        fs::write(
            &torrent,
            runtime.block_on(seedpace_engine::create(&source_dir, vec![], None))?,
        )?;
        let state = root.join("state");
        let engine = runtime.block_on(Engine::open(&state, Some(Network::local_only(PORT))))?;
        let mut bridge = Bridge::new(engine, runtime.handle());

        bridge.request(Request::Preview(Source::File(torrent)));
        wait_for(&mut bridge, "the preview", |bridge| {
            bridge.preview.is_some()
        });
        let preview = bridge.preview.clone().ok_or("no preview")??;
        let id = preview.id;
        let without_b = preview
            .files
            .iter()
            .filter(|file| file.path != Path::new("b.bin"))
            .map(|file| file.index)
            .collect();

        let add_options = AddOptions {
            dir: destination.clone(),
            files: Some(without_b),
            stopped: true,
            use_existing: true,
            ..AddOptions::default()
        };
        bridge.request(Request::Add(id, add_options));
        wait_for(&mut bridge, "the reply", |bridge| bridge.reply.is_some());
        assert_eq!(bridge.reply, Some(Ok(())));

        bridge.request(Request::ShowDetails(Some(id)));
        wait_for(&mut bridge, "the details", |bridge| {
            bridge.details.is_some()
        });

        bridge.request(Request::CheckRemoval(vec![id]));
        wait_for(&mut bridge, "the preexisting files", |bridge| {
            bridge.preexisting.is_some()
        });
        let at_destination = |name: &str| vec![destination.join("fotos").join(name)];
        assert_eq!(
            bridge.preexisting,
            Some(Preexisting {
                erased: at_destination("c.bin"),
                kept: at_destination("b.bin"),
            })
        );

        bridge.request(Request::Remove(id, true));
        wait_for(&mut bridge, "leaving the list", |bridge| {
            bridge.snapshot().torrents.is_empty()
        });
        bridge.request(Request::Pause(id));
        wait_for(&mut bridge, "the notice", |bridge| {
            !bridge.notices.is_empty()
        });
        bridge.request(Request::ClearNotices);
        assert!(bridge.notices.is_empty());

        // Um magnet novo cancelado não fica na lista.
        // Sem DHT o magnet precisa de um tracker; nesta porta não há ninguém.
        let magnet = Source::Magnet(format!(
            "magnet:?xt=urn:btih:{}&tr=http://127.0.0.1:4259/announce",
            "7".repeat(40)
        ));
        bridge.request(Request::Preview(magnet.clone()));
        wait_for(&mut bridge, "fetching the metadata", |bridge| {
            let torrents = &bridge.snapshot().torrents;
            torrents.first().map(|t| t.state) == Some(State::FetchingMetadata)
        });
        bridge.request(Request::Abandon(magnet));
        wait_for(&mut bridge, "the magnet leaving", |bridge| {
            bridge.snapshot().torrents.is_empty()
        });

        runtime.block_on(bridge.close())?;
        assert_eq!(fs::read(destination.join("fotos/b.bin"))?, b"meu");
        // O aviso diz a verdade: o que estava em `erased` saiu.
        assert!(!destination.join("fotos/c.bin").exists());
        Ok(())
    }
}
