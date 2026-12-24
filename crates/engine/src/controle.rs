//! Um torrent da lista: lê os fatos e monta o `Summary`.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use seedpace_core::{
    Details, Error, FileDetails, Id, Preview, PreviewFile, Summary, path, queue,
    state::{Condition, Facts, Intent},
};
use tokio::task::AbortHandle;

use crate::{
    guarda::Registro,
    rqbit::{Ficha, Leitura, Punho},
};

const CELULAS_DO_CANAL: usize = 48;
/// O canal grande mostra um pedaço por célula até este tanto.
const CELULAS_DO_DETALHE: usize = 480;

pub struct Item {
    pub registro: Registro,
    /// `None` enquanto o magnet não traz os metadados, ou se a cópia do `.torrent` se perdeu.
    previa: Option<Arc<Preview>>,
    /// Guardada na primeira vez que alguém pede o detalhe.
    pub ficha: Option<Ficha>,
    /// `None` fora da librqbit.
    pub punho: Option<Punho>,
    /// Por que o torrent está fora da librqbit.
    pub falha: Option<Error>,
    /// Alguém pausou no meio da conferência. A librqbit não diferencia isso de "conferindo".
    pub conferencia_interrompida: bool,
    pub busca: Option<Busca>,
    /// Só dos arquivos escolhidos.
    size: u64,
    /// Última leitura do contador da librqbit. Ver `queue::accumulate`.
    ultimo_enviado: u64,
}

/// Busca de metadados. Soltar cancela.
pub struct Busca(pub AbortHandle);

impl Drop for Busca {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Item {
    pub fn novo(id: Id, name: String) -> Self {
        Self::guardado(Registro {
            id,
            name,
            magnet: None,
            adicao: None,
            dir: None,
            files: None,
            ja_existiam: Vec::new(),
            colocado: false,
            intent: Intent::Run,
            uploaded: 0,
            added_at: agora(),
            completed_at: None,
        })
    }

    pub fn guardado(registro: Registro) -> Self {
        Self {
            registro,
            previa: None,
            ficha: None,
            punho: None,
            falha: None,
            conferencia_interrompida: false,
            busca: None,
            size: 0,
            ultimo_enviado: 0,
        }
    }

    pub fn previa(&self) -> Option<&Arc<Preview>> {
        self.previa.as_ref()
    }

    pub fn conhecer(&mut self, previa: Preview) {
        self.registro.name.clone_from(&previa.name);
        self.previa = Some(Arc::new(previa));
        self.ficha = None;
        self.medir();
    }

    pub fn escolher(&mut self, files: Option<Vec<usize>>) {
        self.registro.files = files;
        self.medir();
    }

    fn medir(&mut self) {
        self.size = self.previa.as_ref().map_or(0, |previa| {
            escolhidos(previa, self.registro.files.as_deref())
                .map(|arquivo| arquivo.size)
                .sum()
        });
    }

    /// Pasta final, já com a subpasta do torrent.
    pub fn destination(&self) -> Option<PathBuf> {
        let previa = self.previa.as_ref()?;
        let dir = self.registro.dir.as_ref()?;
        Some(path::destination(dir, previa))
    }

    /// Onde caem todos os arquivos dele, conhecidos ou não: a subpasta do torrent ou o arquivo solto.
    pub fn lugar(&self) -> Option<PathBuf> {
        Some(self.registro.dir.as_ref()?.join(&self.registro.name))
    }

    /// Caminho final de cada arquivo do torrent.
    pub fn caminhos(&self) -> Vec<PathBuf> {
        let (Some(previa), Some(destination)) = (&self.previa, self.destination()) else {
            return Vec::new();
        };
        previa
            .files
            .iter()
            .map(|arquivo| destination.join(&arquivo.path))
            .collect()
    }

    /// Toda leitura passa por aqui, para o enviado não perder o que a librqbit zera ao pausar.
    pub fn ler(&mut self) -> Leitura {
        let mut leitura = match &self.punho {
            Some(punho) => punho.ler(),
            None => Leitura::de_fora(self.situacao_fora()),
        };
        if leitura.condition != Condition::Checking {
            self.conferencia_interrompida = false;
        }
        if self.conferencia_interrompida {
            leitura.condition = Condition::CheckInterrupted;
        }
        (self.registro.uploaded, self.ultimo_enviado) = queue::accumulate(
            self.registro.uploaded,
            self.ultimo_enviado,
            leitura.uploaded,
        );
        leitura
    }

    fn situacao_fora(&self) -> Condition {
        if let Some(falha) = &self.falha {
            return Condition::NotInEngine(falha.to_string());
        }
        if self.registro.dir.is_some() {
            // Entre registrar e a librqbit aceitar, a conferência está por começar.
            return Condition::Checking;
        }
        match self.previa {
            Some(_) => Condition::NoChoice,
            None => Condition::NoMetadata,
        }
    }

    pub fn fatos(&mut self) -> (Facts, Leitura) {
        let leitura = self.ler();
        let fatos = Facts {
            id: self.registro.id,
            condition: leitura.condition.clone(),
            complete: leitura.complete,
            intent: self.registro.intent,
            uploaded: self.registro.uploaded,
            size: self.size,
        };
        (fatos, leitura)
    }

    pub fn resumir(&mut self, position: u32) -> Summary {
        let (fatos, leitura) = self.fatos();
        if matches!(fatos.condition, Condition::Active | Condition::Paused) {
            self.registro.completed_at = fatos
                .complete
                .then(|| self.registro.completed_at.unwrap_or_else(agora));
        }
        let downloaded = leitura.downloaded.min(self.size);
        let falta = self.size - downloaded;
        let dir = self
            .destination()
            .or_else(|| self.registro.dir.clone())
            .or_else(|| Some(self.registro.adicao.as_ref()?.dir.clone()))
            .unwrap_or_default();
        Summary {
            id: fatos.id,
            name: self.registro.name.clone(),
            dir,
            state: fatos.state(),
            error: fatos.error().map(ToOwned::to_owned),
            awaiting_choice: self.previa.is_some() && self.registro.dir.is_none(),
            size: self.size,
            downloaded,
            uploaded: self.registro.uploaded,
            down_rate: leitura.down_rate,
            up_rate: leitura.up_rate,
            eta: falta
                .checked_div(leitura.down_rate)
                .filter(|_| !leitura.complete)
                .map(Duration::from_secs),
            peers: leitura.peers,
            position,
            piece_bar: self.mapa(CELULAS_DO_CANAL),
            added_at: self.registro.added_at,
            completed_at: self.registro.completed_at,
        }
    }

    fn mapa(&self, celulas: usize) -> Vec<u8> {
        self.punho
            .as_ref()
            .map_or_else(Vec::new, |punho| punho.mapa(celulas))
    }

    pub fn detalhar(&mut self, ficha: Ficha) -> Details {
        let por_arquivo = self.ler().por_arquivo;
        let registro = &self.registro;
        let ja_existiam: HashSet<_> = registro.ja_existiam.iter().collect();
        let escolha: Option<HashSet<_>> = registro
            .files
            .as_ref()
            .map(|indices| indices.iter().collect());
        let files = self.previa.iter().flat_map(|previa| &previa.files);
        let files = files.map(|arquivo| FileDetails {
            index: arquivo.index,
            path: arquivo.path.clone(),
            size: arquivo.size,
            downloaded: por_arquivo.get(arquivo.index).copied().unwrap_or(0),
            selected: escolha
                .as_ref()
                .is_none_or(|escolha| escolha.contains(&arquivo.index)),
            preexisting: ja_existiam.contains(&arquivo.index),
        });
        Details {
            files: files.collect(),
            pieces: self.mapa(CELULAS_DO_DETALHE.min(ficha.piece_count as usize)),
            piece_count: ficha.piece_count,
            piece_size: ficha.piece_size,
            trackers: ficha.trackers,
            magnet: ficha.magnet,
        }
    }
}

/// Arquivos da prévia que a escolha inclui. `None` são todos.
pub fn escolhidos<'a>(
    previa: &'a Preview,
    escolha: Option<&'a [usize]>,
) -> impl Iterator<Item = &'a PreviewFile> {
    previa
        .files
        .iter()
        .filter(move |arquivo| escolha.is_none_or(|indices| indices.contains(&arquivo.index)))
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |desde| desde.as_secs())
}
