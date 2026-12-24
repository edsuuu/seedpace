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
    rqbit::{Handle, Metadata, Reading},
    store::Record,
};

const PIECE_BAR_CELLS: usize = 48;
/// O canal grande mostra um pedaço por célula até este tanto.
const DETAILS_CELLS: usize = 480;

pub struct Item {
    pub record: Record,
    /// `None` enquanto o magnet não traz os metadados, ou se a cópia do `.torrent` se perdeu.
    preview: Option<Arc<Preview>>,
    /// Guardada na primeira vez que alguém pede o detalhe.
    pub metadata: Option<Metadata>,
    /// `None` fora da librqbit.
    pub handle: Option<Handle>,
    /// Por que o torrent está fora da librqbit.
    pub failure: Option<Error>,
    /// Alguém pausou no meio da conferência. A librqbit não diferencia isso de "conferindo".
    pub check_interrupted: bool,
    pub fetch: Option<Fetch>,
    /// Só dos arquivos escolhidos.
    size: u64,
    /// Última leitura do contador da librqbit. Ver `queue::accumulate`.
    last_uploaded: u64,
}

/// Busca de metadados. Soltar cancela.
pub struct Fetch(pub AbortHandle);

impl Drop for Fetch {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Item {
    pub fn new(id: Id, name: String) -> Self {
        Self::saved(Record {
            id,
            name,
            magnet: None,
            pending_add: None,
            dir: None,
            files: None,
            preexisting: Vec::new(),
            placed: false,
            intent: Intent::Run,
            uploaded: 0,
            added_at: now(),
            completed_at: None,
        })
    }

    pub fn saved(record: Record) -> Self {
        Self {
            record,
            preview: None,
            metadata: None,
            handle: None,
            failure: None,
            check_interrupted: false,
            fetch: None,
            size: 0,
            last_uploaded: 0,
        }
    }

    pub fn preview(&self) -> Option<&Arc<Preview>> {
        self.preview.as_ref()
    }

    pub fn set_preview(&mut self, preview: Preview) {
        self.record.name.clone_from(&preview.name);
        self.preview = Some(Arc::new(preview));
        self.metadata = None;
        self.measure();
    }

    pub fn select(&mut self, files: Option<Vec<usize>>) {
        self.record.files = files;
        self.measure();
    }

    fn measure(&mut self) {
        self.size = self.preview.as_ref().map_or(0, |preview| {
            selected_files(preview, self.record.files.as_deref())
                .map(|file| file.size)
                .sum()
        });
    }

    /// Pasta final, já com a subpasta do torrent.
    pub fn destination(&self) -> Option<PathBuf> {
        let preview = self.preview.as_ref()?;
        let dir = self.record.dir.as_ref()?;
        Some(path::destination(dir, preview))
    }

    /// Onde caem todos os arquivos dele, conhecidos ou não: a subpasta do torrent ou o arquivo solto.
    pub fn location(&self) -> Option<PathBuf> {
        Some(self.record.dir.as_ref()?.join(&self.record.name))
    }

    /// Caminho final de cada arquivo do torrent.
    pub fn paths(&self) -> Vec<PathBuf> {
        let (Some(preview), Some(destination)) = (&self.preview, self.destination()) else {
            return Vec::new();
        };
        preview
            .files
            .iter()
            .map(|file| destination.join(&file.path))
            .collect()
    }

    /// Toda leitura passa por aqui, para o enviado não perder o que a librqbit zera ao pausar.
    pub fn read(&mut self) -> Reading {
        let mut reading = match &self.handle {
            Some(handle) => handle.read(),
            None => Reading::outside(self.outside_condition()),
        };
        if reading.condition != Condition::Checking {
            self.check_interrupted = false;
        }
        if self.check_interrupted {
            reading.condition = Condition::CheckInterrupted;
        }
        (self.record.uploaded, self.last_uploaded) =
            queue::accumulate(self.record.uploaded, self.last_uploaded, reading.uploaded);
        reading
    }

    fn outside_condition(&self) -> Condition {
        if let Some(failure) = &self.failure {
            return Condition::NotInEngine(failure.to_string());
        }
        if self.record.dir.is_some() {
            // Entre registrar e a librqbit aceitar, a conferência está por começar.
            return Condition::Checking;
        }
        match self.preview {
            Some(_) => Condition::NoChoice,
            None => Condition::NoMetadata,
        }
    }

    pub fn facts(&mut self) -> (Facts, Reading) {
        let reading = self.read();
        let facts = Facts {
            id: self.record.id,
            condition: reading.condition.clone(),
            complete: reading.complete,
            intent: self.record.intent,
            uploaded: self.record.uploaded,
            size: self.size,
        };
        (facts, reading)
    }

    pub fn summarize(&mut self, position: u32) -> Summary {
        let (facts, reading) = self.facts();
        if matches!(facts.condition, Condition::Active | Condition::Paused) {
            self.record.completed_at = facts
                .complete
                .then(|| self.record.completed_at.unwrap_or_else(now));
        }
        let downloaded = reading.downloaded.min(self.size);
        let missing = self.size - downloaded;
        let dir = self
            .destination()
            .or_else(|| self.record.dir.clone())
            .or_else(|| Some(self.record.pending_add.as_ref()?.dir.clone()))
            .unwrap_or_default();
        Summary {
            id: facts.id,
            name: self.record.name.clone(),
            dir,
            state: facts.state(),
            error: facts.error().map(ToOwned::to_owned),
            awaiting_choice: self.preview.is_some() && self.record.dir.is_none(),
            size: self.size,
            downloaded,
            uploaded: self.record.uploaded,
            down_rate: reading.down_rate,
            up_rate: reading.up_rate,
            eta: missing
                .checked_div(reading.down_rate)
                .filter(|_| !reading.complete)
                .map(Duration::from_secs),
            peers: reading.peers,
            position,
            piece_bar: self.piece_map(PIECE_BAR_CELLS),
            added_at: self.record.added_at,
            completed_at: self.record.completed_at,
        }
    }

    fn piece_map(&self, cells: usize) -> Vec<u8> {
        self.handle
            .as_ref()
            .map_or_else(Vec::new, |handle| handle.piece_map(cells))
    }

    pub fn details(&mut self, metadata: Metadata) -> Details {
        let per_file = self.read().per_file;
        let record = &self.record;
        let preexisting: HashSet<_> = record.preexisting.iter().collect();
        let selection: Option<HashSet<_>> = record
            .files
            .as_ref()
            .map(|indices| indices.iter().collect());
        let files = self.preview.iter().flat_map(|preview| &preview.files);
        let files = files.map(|file| FileDetails {
            index: file.index,
            path: file.path.clone(),
            size: file.size,
            downloaded: per_file.get(file.index).copied().unwrap_or(0),
            selected: selection
                .as_ref()
                .is_none_or(|selection| selection.contains(&file.index)),
            preexisting: preexisting.contains(&file.index),
        });
        Details {
            files: files.collect(),
            pieces: self.piece_map(DETAILS_CELLS.min(metadata.piece_count as usize)),
            piece_count: metadata.piece_count,
            piece_size: metadata.piece_size,
            trackers: metadata.trackers,
            magnet: metadata.magnet,
        }
    }
}

/// Arquivos da prévia que a escolha inclui. `None` são todos.
pub fn selected_files<'a>(
    preview: &'a Preview,
    selection: Option<&'a [usize]>,
) -> impl Iterator<Item = &'a PreviewFile> {
    preview
        .files
        .iter()
        .filter(move |file| selection.is_none_or(|indices| indices.contains(&file.index)))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}
