//! Liga a tela ao motor: cada pedido vira uma ação, e as respostas esperam o próximo quadro.

use std::{
    path::Path,
    sync::{Arc, OnceLock, mpsc},
    time::Duration,
};

use correnteza_motor::{Motor, id_do_magnet};
use correnteza_nucleo::{Detalhe, Erro, Fonte, Id, Previa, Retrato};
use correnteza_tela::{Entrada, JaExistiam, Pedido};
use eframe::egui::Context;
use tokio::{
    runtime::Handle,
    sync::{mpsc as fila, watch},
    task::JoinHandle,
};

const CICLO_DO_DETALHE: Duration = Duration::from_millis(500);
const MAXIMO_DE_AVISOS: usize = 20;
const PRAZO_DAS_ACOES: Duration = Duration::from_secs(5);

enum Acao {
    Pedido(Pedido),
    /// Cancelar a busca e tirar da lista o magnet que só entrou por causa dela.
    Desistir(JoinHandle<()>, Option<Id>),
}

enum Evento {
    /// Com o número da busca: resposta de busca antiga não vale.
    Previa(u64, Result<Previa, Erro>),
    Resposta(Result<(), Erro>),
    JaExistiam(JaExistiam),
    Detalhe(Box<(Id, Detalhe)>),
    Aviso(String),
}

struct Busca {
    fonte: Fonte,
    tarefa: JoinHandle<()>,
    /// Só o magnet que ainda não estava na lista sai dela se a pessoa desistir.
    novo: Option<Id>,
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
    motor: Arc<Motor>,
    runtime: Handle,
    correio: Correio,
    eventos: mpsc::Receiver<Evento>,
    acoes: fila::UnboundedSender<Acao>,
    trabalho: JoinHandle<()>,
    alvo: watch::Sender<Option<Id>>,
    detalhes: JoinHandle<()>,
    busca: Option<Busca>,
    buscas: u64,
    previa: Option<Result<Previa, Erro>>,
    resposta: Option<Result<(), Erro>>,
    ja_existiam: Option<JaExistiam>,
    detalhe: Option<(Id, Detalhe)>,
    avisos: Vec<String>,
}

impl Ponte {
    pub fn nova(motor: Motor, runtime: &Handle) -> Self {
        let motor = Arc::new(motor);
        let (manda, eventos) = mpsc::channel();
        let correio = Correio {
            eventos: manda,
            janela: Arc::default(),
        };
        let (acoes, pendentes) = fila::unbounded_channel();
        let (alvo, escolhido) = watch::channel(None);
        Self {
            trabalho: runtime.spawn(trabalhar(motor.clone(), pendentes, correio.clone())),
            detalhes: runtime.spawn(acompanhar(motor.clone(), escolhido, correio.clone())),
            motor,
            runtime: runtime.clone(),
            correio,
            eventos,
            acoes,
            alvo,
            busca: None,
            buscas: 0,
            previa: None,
            resposta: None,
            ja_existiam: None,
            detalhe: None,
            avisos: Vec::new(),
        }
    }

    /// Daqui em diante, retrato novo e resposta redesenham a janela. Nada mais a acorda.
    pub fn ligar(&self, janela: &Context) {
        if self.correio.janela.set(janela.clone()).is_err() {
            return;
        }
        let (janela, mut retratos) = (janela.clone(), self.motor.assinar());
        self.runtime.spawn(async move {
            while retratos.changed().await.is_ok() {
                janela.request_repaint();
            }
        });
    }

    pub fn retrato(&self) -> Arc<Retrato> {
        self.motor.retrato()
    }

    pub fn receber(&mut self) {
        while let Ok(evento) = self.eventos.try_recv() {
            match evento {
                Evento::Previa(busca, previa) if busca == self.buscas => self.previa = Some(previa),
                Evento::Previa(..) => {}
                Evento::Resposta(resposta) => self.resposta = Some(resposta),
                Evento::JaExistiam(ja_existiam) => self.ja_existiam = Some(ja_existiam),
                Evento::Detalhe(detalhe) => self.detalhe = Some(*detalhe),
                Evento::Aviso(aviso) => {
                    self.avisos.push(aviso);
                    let sobram = self.avisos.len().saturating_sub(MAXIMO_DE_AVISOS);
                    self.avisos.drain(..sobram);
                }
            }
        }
    }

    pub fn entrada<'a>(&'a self, retrato: &'a Retrato) -> Entrada<'a> {
        Entrada {
            retrato,
            detalhe: self.detalhe.as_ref(),
            previa: self.previa.as_ref(),
            resposta: self.resposta.as_ref(),
            ja_existiam: self.ja_existiam.as_ref(),
            avisos: &self.avisos,
        }
    }

    /// Volta na hora. Os pedidos que precisam da janela do sistema ficam com quem tem a janela.
    pub fn pedir(&mut self, pedido: Pedido) {
        match pedido {
            Pedido::Previa(fonte) => self.buscar(fonte),
            Pedido::Desistir(fonte) => self.desistir(&fonte),
            Pedido::Detalhar(alvo) => {
                self.alvo.send_replace(alvo);
            }
            Pedido::LimparAvisos => self.avisos.clear(),
            // Resolvidos pela janela.
            Pedido::EscolherPasta | Pedido::EscolherTorrents | Pedido::AbrirPasta(_) => {}
            pedido => {
                match pedido {
                    Pedido::Adicionar(..) | Pedido::Configurar(_) => self.resposta = None,
                    Pedido::ConferirRemocao(_) => self.ja_existiam = None,
                    _ => {}
                }
                // O receptor só some depois de `fechar`.
                self.acoes.send(Acao::Pedido(pedido)).ok();
            }
        }
    }

    pub fn avisar(&mut self, aviso: String) {
        self.correio.mandar(Evento::Aviso(aviso));
    }

    fn buscar(&mut self, fonte: Fonte) {
        // Soltar o futuro não cancela a busca do magnet: quem cancela é `Desistir`.
        if let Some(anterior) = self.busca.take() {
            anterior.tarefa.abort();
        }
        self.previa = None;
        self.buscas += 1;
        let novo = match &fonte {
            Fonte::Magnet(magnet) => id_do_magnet(magnet)
                .ok()
                .filter(|id| !self.retrato().torrents.iter().any(|t| t.id == *id)),
            _ => None,
        };
        let (motor, correio, numero) = (self.motor.clone(), self.correio.clone(), self.buscas);
        let pedida = fonte.clone();
        let tarefa = self.runtime.spawn(async move {
            let previa = motor.previa(pedida).await;
            correio.mandar(Evento::Previa(numero, previa));
        });
        self.busca = Some(Busca {
            fonte,
            tarefa,
            novo,
        });
    }

    fn desistir(&mut self, fonte: &Fonte) {
        let Some(busca) = self.busca.take_if(|busca| busca.fonte == *fonte) else {
            return;
        };
        busca.tarefa.abort();
        self.acoes
            .send(Acao::Desistir(busca.tarefa, busca.novo))
            .ok();
    }

    /// Termina o que está em andamento e fecha o motor do jeito limpo.
    ///
    /// # Errors
    /// `Motor` se uma ação não terminar ou se o motor não fechar a tempo.
    pub async fn fechar(self) -> Result<(), Erro> {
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
            .map_err(|_| Erro::Motor("uma ação não terminou a tempo".to_owned()))?
            .map_err(|erro| Erro::Motor(erro.to_string()))?;
        Arc::into_inner(motor)
            .ok_or_else(|| Erro::Motor("o motor ainda estava em uso".to_owned()))?
            .fechar()
            .await
    }
}

/// Uma ação por vez, na ordem em que foram pedidas.
async fn trabalhar(
    motor: Arc<Motor>,
    mut pendentes: fila::UnboundedReceiver<Acao>,
    correio: Correio,
) {
    while let Some(acao) = pendentes.recv().await {
        match acao {
            Acao::Pedido(pedido) => atender(&motor, pedido, &correio).await,
            Acao::Desistir(busca, novo) => {
                busca.await.ok();
                let Some(id) = novo else { continue };
                match motor.remover(id, false).await {
                    // Cancelado antes de chegar à lista.
                    Ok(()) | Err(Erro::NaoEncontrado(_)) => {}
                    Err(erro) => correio.mandar(Evento::Aviso(erro.to_string())),
                }
            }
        }
    }
}

async fn atender(motor: &Motor, pedido: Pedido, correio: &Correio) {
    let (id, resultado) = match pedido {
        Pedido::Adicionar(id, adicao) => {
            let resposta = motor.adicionar(id, adicao).await;
            return correio.mandar(Evento::Resposta(resposta));
        }
        Pedido::Configurar(config) => {
            let resposta = motor.configurar(config).await;
            return correio.mandar(Evento::Resposta(resposta));
        }
        Pedido::ConferirRemocao(ids) => {
            let ja_existiam = o_que_ja_existia(motor, &ids).await;
            return correio.mandar(Evento::JaExistiam(ja_existiam));
        }
        Pedido::Pausar(id) => (id, motor.pausar(id).await),
        Pedido::Retomar(id) => (id, motor.retomar(id).await),
        Pedido::Verificar(id) => (id, motor.verificar(id).await),
        Pedido::MoverNaFila(id, para) => (id, motor.mover_na_fila(id, para).await),
        Pedido::EscolherArquivos(id, arquivos) => {
            let resultado = motor.escolher_arquivos(id, arquivos).await;
            // Sem esperar o ciclo, para a caixa marcada não voltar atrás por um instante.
            if let Ok(detalhe) = motor.detalhe(id).await {
                correio.mandar(Evento::Detalhe(Box::new((id, detalhe))));
            }
            (id, resultado)
        }
        Pedido::Remover(id, apagar) => {
            // O nome é lido antes: depois de remover ele não está mais na lista.
            let nome = nome(motor, id);
            if let Err(erro) = motor.remover(id, apagar).await {
                correio.mandar(Evento::Aviso(format!("{nome}: {erro}")));
            }
            return;
        }
        // `Ponte::pedir` já resolveu o resto.
        _ => return,
    };
    if let Err(erro) = resultado {
        correio.mandar(Evento::Aviso(format!("{}: {erro}", nome(motor, id))));
    }
}

fn nome(motor: &Motor, id: Id) -> String {
    let retrato = motor.retrato();
    let torrent = retrato.torrents.iter().find(|torrent| torrent.id == id);
    torrent.map_or_else(|| id.to_string(), |torrent| torrent.nome.clone())
}

/// Dos arquivos que já estavam na pasta, "remover apagando" leva os escolhidos e deixa os outros.
// ponytail: não prevê arquivo que cresceu depois de baixado nem adição que falhou no meio; o motor
// não apaga nenhum dos dois e avisa o primeiro. Para listar antes, o motor teria de simular a remoção.
async fn o_que_ja_existia(motor: &Motor, ids: &[Id]) -> JaExistiam {
    let retrato = motor.retrato();
    let mut ja_existiam = JaExistiam::default();
    for torrent in retrato.torrents.iter().filter(|t| ids.contains(&t.id)) {
        // Só falha se o torrent saiu da lista, e aí não há o que apagar.
        let Ok(detalhe) = motor.detalhe(torrent.id).await else {
            continue;
        };
        for arquivo in detalhe.arquivos.iter().filter(|a| a.ja_existia) {
            let lista = if arquivo.escolhido {
                &mut ja_existiam.saem
            } else {
                &mut ja_existiam.ficam
            };
            lista.push(torrent.pasta.join(&arquivo.caminho));
        }
    }
    ja_existiam
}

/// Lê o detalhe do selecionado e só avisa a janela quando ele muda.
async fn acompanhar(motor: Arc<Motor>, mut alvo: watch::Receiver<Option<Id>>, correio: Correio) {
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
        let atual = motor.detalhe(id).await.ok().map(|detalhe| (id, detalhe));
        if atual == ultimo {
            continue;
        }
        ultimo.clone_from(&atual);
        if let Some(detalhe) = atual {
            correio.mandar(Evento::Detalhe(Box::new(detalhe)));
        }
    }
}

/// Argumento ou texto colado: magnet ou caminho de `.torrent`.
pub fn fonte(texto: &str) -> Fonte {
    let magnet = texto
        .get(..7)
        .is_some_and(|inicio| inicio.eq_ignore_ascii_case("magnet:"));
    if magnet {
        return Fonte::Magnet(texto.to_owned());
    }
    Fonte::Arquivo(Path::new(texto).to_owned())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use correnteza_nucleo::{Adicao, Estado, Rede};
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
            ponte.avisos,
            ponte.previa,
            ponte.retrato().torrents
        );
    }

    #[test]
    fn magnet_e_argumento_sao_reconhecidos() {
        assert!(matches!(fonte("MAGNET:?xt=urn:btih:00"), Fonte::Magnet(_)));
        assert!(matches!(fonte("magnet.torrent"), Fonte::Arquivo(_)));
        assert!(matches!(fonte("çãé"), Fonte::Arquivo(_)));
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
            .prefix("correnteza-")
            .tempdir_in(base)?;
        let raiz = temporaria.path().canonicalize()?;
        let destino = raiz.join("destino");
        let origem = raiz.join("fotos");
        fs::create_dir_all(destino.join("fotos"))?;
        fs::create_dir_all(&origem)?;
        fs::write(origem.join("a.bin"), vec![1; 40_000])?;
        fs::write(origem.join("b.bin"), vec![2; 40_000])?;
        // Já está no destino antes do torrent, e não vai ser escolhido.
        fs::write(destino.join("fotos/b.bin"), b"meu")?;
        // Este também já estava, e vai ser escolhido: "remover apagando" o leva junto.
        fs::write(origem.join("c.bin"), vec![3; 40_000])?;
        fs::write(destino.join("fotos/c.bin"), vec![3; 40_000])?;

        let runtime = Runtime::new()?;
        let torrent = raiz.join("fotos.torrent");
        fs::write(
            &torrent,
            runtime.block_on(correnteza_motor::criar(&origem, vec![], None))?,
        )?;
        let estado = raiz.join("estado");
        let motor = runtime.block_on(Motor::abrir(&estado, Some(Rede::so_local(PORTA))))?;
        let mut ponte = Ponte::nova(motor, runtime.handle());

        ponte.pedir(Pedido::Previa(Fonte::Arquivo(torrent)));
        esperar(&mut ponte, "a prévia", |ponte| ponte.previa.is_some());
        let previa = ponte.previa.clone().ok_or("sem prévia")??;
        let id = previa.id;
        let sem_o_b = previa
            .arquivos
            .iter()
            .filter(|arquivo| arquivo.caminho != Path::new("b.bin"))
            .map(|arquivo| arquivo.indice)
            .collect();

        let adicao = Adicao {
            pasta: destino.clone(),
            arquivos: Some(sem_o_b),
            parado: true,
            usar_existentes: true,
            ..Adicao::default()
        };
        ponte.pedir(Pedido::Adicionar(id, adicao));
        esperar(&mut ponte, "a resposta", |ponte| ponte.resposta.is_some());
        assert_eq!(ponte.resposta, Some(Ok(())));

        ponte.pedir(Pedido::Detalhar(Some(id)));
        esperar(&mut ponte, "o detalhe", |ponte| ponte.detalhe.is_some());

        ponte.pedir(Pedido::ConferirRemocao(vec![id]));
        esperar(&mut ponte, "o que já existia", |ponte| {
            ponte.ja_existiam.is_some()
        });
        let no_destino = |nome: &str| vec![destino.join("fotos").join(nome)];
        assert_eq!(
            ponte.ja_existiam,
            Some(JaExistiam {
                saem: no_destino("c.bin"),
                ficam: no_destino("b.bin"),
            })
        );

        ponte.pedir(Pedido::Remover(id, true));
        esperar(&mut ponte, "sair da lista", |ponte| {
            ponte.retrato().torrents.is_empty()
        });
        ponte.pedir(Pedido::Pausar(id));
        esperar(&mut ponte, "o aviso", |ponte| !ponte.avisos.is_empty());
        ponte.pedir(Pedido::LimparAvisos);
        assert!(ponte.avisos.is_empty());

        // Um magnet novo cancelado não fica na lista.
        // Sem DHT o magnet precisa de um tracker; nesta porta não há ninguém.
        let magnet = Fonte::Magnet(format!(
            "magnet:?xt=urn:btih:{}&tr=http://127.0.0.1:4259/announce",
            "7".repeat(40)
        ));
        ponte.pedir(Pedido::Previa(magnet.clone()));
        esperar(&mut ponte, "buscar os metadados", |ponte| {
            let torrents = &ponte.retrato().torrents;
            torrents.first().map(|t| t.estado) == Some(Estado::BuscandoMetadados)
        });
        ponte.pedir(Pedido::Desistir(magnet));
        esperar(&mut ponte, "o magnet sair", |ponte| {
            ponte.retrato().torrents.is_empty()
        });

        runtime.block_on(ponte.fechar())?;
        assert_eq!(fs::read(destino.join("fotos/b.bin"))?, b"meu");
        // O aviso diz a verdade: o que estava em `saem` saiu.
        assert!(!destino.join("fotos/c.bin").exists());
        Ok(())
    }
}
