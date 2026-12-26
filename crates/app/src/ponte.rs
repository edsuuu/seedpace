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
    sync::{mpsc as fila, watch},
    task::JoinHandle,
};

const CICLO_DO_DETALHE: Duration = Duration::from_millis(500);
const MAXIMO_DE_AVISOS: usize = 20;
const PRAZO_DAS_ACOES: Duration = Duration::from_secs(5);

enum Action {
    Request(Request),
    /// Cancelar a busca e tirar da lista o magnet que só entrou por causa dela.
    Abandon(JoinHandle<()>, Option<Id>),
}

enum Evento {
    /// Com o número da busca: resposta de busca antiga não vale.
    Preview(u64, Result<Preview, Error>),
    Resposta(Result<(), Error>),
    Preexisting(Preexisting),
    Details(Box<(Id, Details)>),
    Aviso(String),
}

struct Busca {
    fonte: Source,
    tarefa: JoinHandle<()>,
    /// Só o magnet que ainda não estava na lista sai dela se a pessoa desistir.
    new_id: Option<Id>,
}

/// Manda o que aconteceu para a janela e a acorda.
#[derive(Clone)]
struct Correio {
    eventos: mpsc::Sender<Evento>,
    janela: Arc<OnceLock<Context>>,
}

impl Correio {
    fn mandar(&self, evento: Evento) {
        // A janela fechando não lê mais nada.
        if self.eventos.send(evento).is_ok()
            && let Some(janela) = self.janela.get()
        {
            janela.request_repaint();
        }
    }
}

pub struct Ponte {
    motor: Arc<Engine>,
    runtime: Handle,
    correio: Correio,
    eventos: mpsc::Receiver<Evento>,
    acoes: fila::UnboundedSender<Action>,
    trabalho: JoinHandle<()>,
    alvo: watch::Sender<Option<Id>>,
    detalhes: JoinHandle<()>,
    busca: Option<Busca>,
    buscas: u64,
    preview: Option<Result<Preview, Error>>,
    reply: Option<Result<(), Error>>,
    preexisting: Option<Preexisting>,
    details: Option<(Id, Details)>,
    notices: Vec<String>,
}

impl Ponte {
    pub fn new(motor: Engine, runtime: &Handle) -> Self {
        let motor = Arc::new(motor);
        let (manda, eventos) = mpsc::channel();
        let correio = Correio {
            eventos: manda,
            janela: Arc::default(),
        };
        let (acoes, pendentes) = fila::unbounded_channel();
        let (alvo, selected) = watch::channel(None);
        Self {
            trabalho: runtime.spawn(trabalhar(motor.clone(), pendentes, correio.clone())),
            detalhes: runtime.spawn(acompanhar(motor.clone(), selected, correio.clone())),
            motor,
            runtime: runtime.clone(),
            correio,
            eventos,
            acoes,
            alvo,
            busca: None,
            buscas: 0,
            preview: None,
            reply: None,
            preexisting: None,
            details: None,
            notices: Vec::new(),
        }
    }

    /// Daqui em diante, retrato novo e resposta redesenham a janela. Nada mais a acorda.
    pub fn ligar(&self, janela: &Context) {
        if self.correio.janela.set(janela.clone()).is_err() {
            return;
        }
        let (janela, mut retratos) = (janela.clone(), self.motor.subscribe());
        self.runtime.spawn(async move {
            while retratos.changed().await.is_ok() {
                janela.request_repaint();
            }
        });
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.motor.snapshot()
    }

    pub fn receber(&mut self) {
        while let Ok(evento) = self.eventos.try_recv() {
            match evento {
                Evento::Preview(busca, preview) if busca == self.buscas => {
                    self.preview = Some(preview)
                }
                Evento::Preview(..) => {}
                Evento::Resposta(reply) => self.reply = Some(reply),
                Evento::Preexisting(preexisting) => self.preexisting = Some(preexisting),
                Evento::Details(details) => self.details = Some(*details),
                Evento::Aviso(notice) => {
                    self.notices.push(notice);
                    let sobram = self.notices.len().saturating_sub(MAXIMO_DE_AVISOS);
                    self.notices.drain(..sobram);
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
    pub fn pedir(&mut self, pedido: Request) {
        match pedido {
            Request::Preview(fonte) => self.buscar(fonte),
            Request::Abandon(fonte) => self.desistir(&fonte),
            Request::ShowDetails(alvo) => {
                self.alvo.send_replace(alvo);
            }
            Request::ClearNotices => self.notices.clear(),
            // Resolvidos pela janela.
            Request::PickFolder | Request::PickTorrents | Request::OpenFolder(_) => {}
            pedido => {
                match pedido {
                    Request::Add(..) | Request::Configure(_) => self.reply = None,
                    Request::CheckRemoval(_) => self.preexisting = None,
                    _ => {}
                }
                // O receptor só some depois de `fechar`.
                self.acoes.send(Action::Request(pedido)).ok();
            }
        }
    }

    pub fn avisar(&mut self, notice: String) {
        self.correio.mandar(Evento::Aviso(notice));
    }

    fn buscar(&mut self, fonte: Source) {
        // Soltar o futuro não cancela a busca do magnet: quem cancela é `Abandon`.
        if let Some(anterior) = self.busca.take() {
            anterior.tarefa.abort();
        }
        self.preview = None;
        self.buscas += 1;
        let new_id = match &fonte {
            Source::Magnet(magnet) => magnet_id(magnet)
                .ok()
                .filter(|id| !self.snapshot().torrents.iter().any(|t| t.id == *id)),
            _ => None,
        };
        let (motor, correio, number) = (self.motor.clone(), self.correio.clone(), self.buscas);
        let pedida = fonte.clone();
        let tarefa = self.runtime.spawn(async move {
            let preview = motor.preview(pedida).await;
            correio.mandar(Evento::Preview(number, preview));
        });
        self.busca = Some(Busca {
            fonte,
            tarefa,
            new_id,
        });
    }

    fn desistir(&mut self, fonte: &Source) {
        let Some(busca) = self.busca.take_if(|busca| busca.fonte == *fonte) else {
            return;
        };
        busca.tarefa.abort();
        self.acoes
            .send(Action::Abandon(busca.tarefa, busca.new_id))
            .ok();
    }

    /// Termina o que está em andamento e fecha o motor do jeito limpo.
    ///
    /// # Errors
    /// `Engine` se uma ação não terminar ou se o motor não fechar a tempo.
    pub async fn fechar(self) -> Result<(), Error> {
        let Self {
            motor,
            acoes,
            trabalho,
            detalhes,
            busca,
            ..
        } = self;
        drop(acoes);
        let presas = [Some(detalhes), busca.map(|busca| busca.tarefa)];
        for tarefa in presas.into_iter().flatten() {
            tarefa.abort();
            // Só esperando ela larga o motor.
            tarefa.await.ok();
        }
        tokio::time::timeout(PRAZO_DAS_ACOES, trabalho)
            .await
            .map_err(|_| Error::Engine("uma ação não terminou a tempo".to_owned()))?
            .map_err(|error| Error::Engine(error.to_string()))?;
        Arc::into_inner(motor)
            .ok_or_else(|| Error::Engine("o motor ainda estava em uso".to_owned()))?
            .close()
            .await
    }
}

/// Uma ação por vez, na ordem em que foram pedidas.
async fn trabalhar(
    motor: Arc<Engine>,
    mut pendentes: fila::UnboundedReceiver<Action>,
    correio: Correio,
) {
    while let Some(acao) = pendentes.recv().await {
        match acao {
            Action::Request(pedido) => atender(&motor, pedido, &correio).await,
            Action::Abandon(busca, new_id) => {
                busca.await.ok();
                let Some(id) = new_id else { continue };
                match motor.remove(id, false).await {
                    // Cancelado antes de chegar à lista.
                    Ok(()) | Err(Error::NotFound(_)) => {}
                    Err(error) => correio.mandar(Evento::Aviso(error.to_string())),
                }
            }
        }
    }
}

async fn atender(motor: &Engine, pedido: Request, correio: &Correio) {
    let (id, resultado) = match pedido {
        Request::Add(id, adicao) => {
            let reply = motor.add(id, adicao).await;
            return correio.mandar(Evento::Resposta(reply));
        }
        Request::Configure(config) => {
            let reply = motor.configure(config).await;
            return correio.mandar(Evento::Resposta(reply));
        }
        Request::CheckRemoval(ids) => {
            let preexisting = o_que_ja_existia(motor, &ids).await;
            return correio.mandar(Evento::Preexisting(preexisting));
        }
        Request::Pause(id) => (id, motor.pause(id).await),
        Request::Resume(id) => (id, motor.resume(id).await),
        Request::Verify(id) => (id, motor.verify(id).await),
        Request::MoveInQueue(id, para) => (id, motor.move_in_queue(id, para).await),
        Request::SelectFiles(id, files) => {
            let resultado = motor.select_files(id, files).await;
            // Sem esperar o ciclo, para a caixa marcada não voltar atrás por um instante.
            if let Ok(details) = motor.details(id).await {
                correio.mandar(Evento::Details(Box::new((id, details))));
            }
            (id, resultado)
        }
        Request::Remove(id, apagar) => {
            // O nome é lido antes: depois de remover ele não está mais na lista.
            let name = name(motor, id);
            if let Err(error) = motor.remove(id, apagar).await {
                correio.mandar(Evento::Aviso(format!("{name}: {error}")));
            }
            return;
        }
        // `Ponte::pedir` já resolveu o resto.
        _ => return,
    };
    if let Err(error) = resultado {
        correio.mandar(Evento::Aviso(format!("{}: {error}", name(motor, id))));
    }
}

fn name(motor: &Engine, id: Id) -> String {
    let snapshot = motor.snapshot();
    let torrent = snapshot.torrents.iter().find(|torrent| torrent.id == id);
    torrent.map_or_else(|| id.to_string(), |torrent| torrent.name.clone())
}

/// Dos arquivos que já estavam na pasta, "remover apagando" leva os escolhidos e deixa os outros.
// ponytail: não prevê arquivo que cresceu depois de baixado nem adição que falhou no meio; o motor
// não apaga nenhum dos dois e avisa o primeiro. Para listar antes, o motor teria de simular a remoção.
async fn o_que_ja_existia(motor: &Engine, ids: &[Id]) -> Preexisting {
    let snapshot = motor.snapshot();
    let mut preexisting = Preexisting::default();
    for torrent in snapshot.torrents.iter().filter(|t| ids.contains(&t.id)) {
        // Só falha se o torrent saiu da lista, e aí não há o que apagar.
        let Ok(details) = motor.details(torrent.id).await else {
            continue;
        };
        for arquivo in details.files.iter().filter(|a| a.preexisting) {
            let list = if arquivo.selected {
                &mut preexisting.erased
            } else {
                &mut preexisting.kept
            };
            list.push(torrent.dir.join(&arquivo.path));
        }
    }
    preexisting
}

/// Lê o detalhe do selecionado e só avisa a janela quando ele muda.
async fn acompanhar(motor: Arc<Engine>, mut alvo: watch::Receiver<Option<Id>>, correio: Correio) {
    let mut relogio = tokio::time::interval(CICLO_DO_DETALHE);
    let mut ultimo = None;
    loop {
        tokio::select! {
            mudou = alvo.changed() => if mudou.is_err() { return },
            _ = relogio.tick() => {}
        }
        let Some(id) = *alvo.borrow_and_update() else {
            continue;
        };
        let atual = motor.details(id).await.ok().map(|details| (id, details));
        if atual == ultimo {
            continue;
        }
        ultimo.clone_from(&atual);
        if let Some(details) = atual {
            correio.mandar(Evento::Details(Box::new(details)));
        }
    }
}

/// Argumento ou texto colado: magnet ou caminho de `.torrent`.
pub fn fonte(text: &str) -> Source {
    let magnet = text
        .get(..7)
        .is_some_and(|inicio| inicio.eq_ignore_ascii_case("magnet:"));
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

    const PORTA: u16 = 4258;

    fn esperar(ponte: &mut Ponte, o_que: &str, pronto: impl Fn(&Ponte) -> bool) {
        for _ in 0..600 {
            ponte.receber();
            if pronto(ponte) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!(
            "não aconteceu: {o_que}; avisos: {:?}; prévia: {:?}; lista: {:?}",
            ponte.notices,
            ponte.preview,
            ponte.snapshot().torrents
        );
    }

    #[test]
    fn magnet_e_argumento_sao_reconhecidos() {
        assert!(matches!(fonte("MAGNET:?xt=urn:btih:00"), Source::Magnet(_)));
        assert!(matches!(fonte("magnet.torrent"), Source::File(_)));
        assert!(matches!(fonte("çãé"), Source::File(_)));
    }

    #[test]
    fn pedidos_chegam_ao_motor_e_o_que_a_pessoa_tinha_fica()
    -> Result<(), Box<dyn std::error::Error>> {
        let do_mac = Path::new("/private/tmp");
        let base = if do_mac.is_dir() {
            do_mac.to_owned()
        } else {
            std::env::temp_dir()
        };
        let temporaria = tempfile::Builder::new()
            .prefix("seedpace-")
            .tempdir_in(base)?;
        let root = seedpace_engine::real_path(temporaria.path())?;
        let destination = root.join("destino");
        let origem = root.join("fotos");
        fs::create_dir_all(destination.join("fotos"))?;
        fs::create_dir_all(&origem)?;
        fs::write(origem.join("a.bin"), vec![1; 40_000])?;
        fs::write(origem.join("b.bin"), vec![2; 40_000])?;
        // Já está no destino antes do torrent, e não vai ser escolhido.
        fs::write(destination.join("fotos/b.bin"), b"meu")?;
        // Este também já estava, e vai ser escolhido: "remover apagando" o leva junto.
        fs::write(origem.join("c.bin"), vec![3; 40_000])?;
        fs::write(destination.join("fotos/c.bin"), vec![3; 40_000])?;

        let runtime = Runtime::new()?;
        let torrent = root.join("fotos.torrent");
        fs::write(
            &torrent,
            runtime.block_on(seedpace_engine::create(&origem, vec![], None))?,
        )?;
        let state = root.join("estado");
        let motor = runtime.block_on(Engine::open(&state, Some(Network::local_only(PORTA))))?;
        let mut ponte = Ponte::new(motor, runtime.handle());

        ponte.pedir(Request::Preview(Source::File(torrent)));
        esperar(&mut ponte, "a prévia", |ponte| ponte.preview.is_some());
        let preview = ponte.preview.clone().ok_or("sem prévia")??;
        let id = preview.id;
        let sem_o_b = preview
            .files
            .iter()
            .filter(|arquivo| arquivo.path != Path::new("b.bin"))
            .map(|arquivo| arquivo.index)
            .collect();

        let adicao = AddOptions {
            dir: destination.clone(),
            files: Some(sem_o_b),
            stopped: true,
            use_existing: true,
            ..AddOptions::default()
        };
        ponte.pedir(Request::Add(id, adicao));
        esperar(&mut ponte, "a resposta", |ponte| ponte.reply.is_some());
        assert_eq!(ponte.reply, Some(Ok(())));

        ponte.pedir(Request::ShowDetails(Some(id)));
        esperar(&mut ponte, "o detalhe", |ponte| ponte.details.is_some());

        ponte.pedir(Request::CheckRemoval(vec![id]));
        esperar(&mut ponte, "o que já existia", |ponte| {
            ponte.preexisting.is_some()
        });
        let no_destino = |name: &str| vec![destination.join("fotos").join(name)];
        assert_eq!(
            ponte.preexisting,
            Some(Preexisting {
                erased: no_destino("c.bin"),
                kept: no_destino("b.bin"),
            })
        );

        ponte.pedir(Request::Remove(id, true));
        esperar(&mut ponte, "sair da lista", |ponte| {
            ponte.snapshot().torrents.is_empty()
        });
        ponte.pedir(Request::Pause(id));
        esperar(&mut ponte, "o aviso", |ponte| !ponte.notices.is_empty());
        ponte.pedir(Request::ClearNotices);
        assert!(ponte.notices.is_empty());

        // Um magnet novo cancelado não fica na lista.
        // Sem DHT o magnet precisa de um tracker; nesta porta não há ninguém.
        let magnet = Source::Magnet(format!(
            "magnet:?xt=urn:btih:{}&tr=http://127.0.0.1:4259/announce",
            "7".repeat(40)
        ));
        ponte.pedir(Request::Preview(magnet.clone()));
        esperar(&mut ponte, "buscar os metadados", |ponte| {
            let torrents = &ponte.snapshot().torrents;
            torrents.first().map(|t| t.state) == Some(State::FetchingMetadata)
        });
        ponte.pedir(Request::Abandon(magnet));
        esperar(&mut ponte, "o magnet sair", |ponte| {
            ponte.snapshot().torrents.is_empty()
        });

        runtime.block_on(ponte.fechar())?;
        assert_eq!(fs::read(destination.join("fotos/b.bin"))?, b"meu");
        // O aviso diz a verdade: o que estava em `erased` saiu.
        assert!(!destination.join("fotos/c.bin").exists());
        Ok(())
    }
}
