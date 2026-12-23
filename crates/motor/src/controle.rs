//! Um torrent da lista: lê os fatos e monta o `Resumo`.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use correnteza_nucleo::{
    ArquivoDetalhe, ArquivoPrevia, Detalhe, Erro, Id, Previa, Resumo, caminho,
    estado::{Fatos, Intencao, Situacao},
    fila,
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
    previa: Option<Arc<Previa>>,
    /// Guardada na primeira vez que alguém pede o detalhe.
    pub ficha: Option<Ficha>,
    /// `None` fora da librqbit.
    pub punho: Option<Punho>,
    /// Por que o torrent está fora da librqbit.
    pub falha: Option<Erro>,
    /// Alguém pausou no meio da conferência. A librqbit não diferencia isso de "conferindo".
    pub conferencia_interrompida: bool,
    pub busca: Option<Busca>,
    /// Só dos arquivos escolhidos.
    tamanho: u64,
    /// Última leitura do contador da librqbit. Ver `fila::acumular`.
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
    pub fn novo(id: Id, nome: String) -> Self {
        Self::guardado(Registro {
            id,
            nome,
            magnet: None,
            adicao: None,
            pasta: None,
            arquivos: None,
            ja_existiam: Vec::new(),
            colocado: false,
            intencao: Intencao::Rodar,
            enviado: 0,
            adicionado_em: agora(),
            concluido_em: None,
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
            tamanho: 0,
            ultimo_enviado: 0,
        }
    }

    pub fn previa(&self) -> Option<&Arc<Previa>> {
        self.previa.as_ref()
    }

    pub fn conhecer(&mut self, previa: Previa) {
        self.registro.nome.clone_from(&previa.nome);
        self.previa = Some(Arc::new(previa));
        self.ficha = None;
        self.medir();
    }

    pub fn escolher(&mut self, arquivos: Option<Vec<usize>>) {
        self.registro.arquivos = arquivos;
        self.medir();
    }

    fn medir(&mut self) {
        self.tamanho = self.previa.as_ref().map_or(0, |previa| {
            escolhidos(previa, self.registro.arquivos.as_deref())
                .map(|arquivo| arquivo.tamanho)
                .sum()
        });
    }

    /// Pasta final, já com a subpasta do torrent.
    pub fn destino(&self) -> Option<PathBuf> {
        let previa = self.previa.as_ref()?;
        let pasta = self.registro.pasta.as_ref()?;
        Some(caminho::destino(pasta, previa))
    }

    /// Onde caem todos os arquivos dele, conhecidos ou não: a subpasta do torrent ou o arquivo solto.
    pub fn lugar(&self) -> Option<PathBuf> {
        Some(self.registro.pasta.as_ref()?.join(&self.registro.nome))
    }

    /// Caminho final de cada arquivo do torrent.
    pub fn caminhos(&self) -> Vec<PathBuf> {
        let (Some(previa), Some(destino)) = (&self.previa, self.destino()) else {
            return Vec::new();
        };
        previa
            .arquivos
            .iter()
            .map(|arquivo| destino.join(&arquivo.caminho))
            .collect()
    }

    /// Toda leitura passa por aqui, para o enviado não perder o que a librqbit zera ao pausar.
    pub fn ler(&mut self) -> Leitura {
        let mut leitura = match &self.punho {
            Some(punho) => punho.ler(),
            None => Leitura::de_fora(self.situacao_fora()),
        };
        if leitura.situacao != Situacao::Conferindo {
            self.conferencia_interrompida = false;
        }
        if self.conferencia_interrompida {
            leitura.situacao = Situacao::ConferenciaInterrompida;
        }
        (self.registro.enviado, self.ultimo_enviado) =
            fila::acumular(self.registro.enviado, self.ultimo_enviado, leitura.enviado);
        leitura
    }

    fn situacao_fora(&self) -> Situacao {
        if let Some(falha) = &self.falha {
            return Situacao::ForaDoMotor(falha.to_string());
        }
        if self.registro.pasta.is_some() {
            // Entre registrar e a librqbit aceitar, a conferência está por começar.
            return Situacao::Conferindo;
        }
        match self.previa {
            Some(_) => Situacao::SemEscolha,
            None => Situacao::SemMetadados,
        }
    }

    pub fn fatos(&mut self) -> (Fatos, Leitura) {
        let leitura = self.ler();
        let fatos = Fatos {
            id: self.registro.id,
            situacao: leitura.situacao.clone(),
            concluido: leitura.concluido,
            intencao: self.registro.intencao,
            enviado: self.registro.enviado,
            tamanho: self.tamanho,
        };
        (fatos, leitura)
    }

    pub fn resumir(&mut self, ordem: u32) -> Resumo {
        let (fatos, leitura) = self.fatos();
        if matches!(fatos.situacao, Situacao::Ativo | Situacao::Pausado) {
            self.registro.concluido_em = fatos
                .concluido
                .then(|| self.registro.concluido_em.unwrap_or_else(agora));
        }
        let baixado = leitura.baixado.min(self.tamanho);
        let falta = self.tamanho - baixado;
        let pasta = self
            .destino()
            .or_else(|| self.registro.pasta.clone())
            .or_else(|| Some(self.registro.adicao.as_ref()?.pasta.clone()))
            .unwrap_or_default();
        Resumo {
            id: fatos.id,
            nome: self.registro.nome.clone(),
            pasta,
            estado: fatos.estado(),
            erro: fatos.erro().map(ToOwned::to_owned),
            aguarda_escolha: self.previa.is_some() && self.registro.pasta.is_none(),
            tamanho: self.tamanho,
            baixado,
            enviado: self.registro.enviado,
            descida: leitura.descida,
            subida: leitura.subida,
            resta: falta
                .checked_div(leitura.descida)
                .filter(|_| !leitura.concluido)
                .map(Duration::from_secs),
            pares: leitura.pares,
            ordem,
            canal: self.mapa(CELULAS_DO_CANAL),
            adicionado_em: self.registro.adicionado_em,
            concluido_em: self.registro.concluido_em,
        }
    }

    fn mapa(&self, celulas: usize) -> Vec<u8> {
        self.punho
            .as_ref()
            .map_or_else(Vec::new, |punho| punho.mapa(celulas))
    }

    pub fn detalhar(&mut self, ficha: Ficha) -> Detalhe {
        let por_arquivo = self.ler().por_arquivo;
        let registro = &self.registro;
        let ja_existiam: HashSet<_> = registro.ja_existiam.iter().collect();
        let escolha: Option<HashSet<_>> = registro
            .arquivos
            .as_ref()
            .map(|indices| indices.iter().collect());
        let arquivos = self.previa.iter().flat_map(|previa| &previa.arquivos);
        let arquivos = arquivos.map(|arquivo| ArquivoDetalhe {
            indice: arquivo.indice,
            caminho: arquivo.caminho.clone(),
            tamanho: arquivo.tamanho,
            baixado: por_arquivo.get(arquivo.indice).copied().unwrap_or(0),
            escolhido: escolha
                .as_ref()
                .is_none_or(|escolha| escolha.contains(&arquivo.indice)),
            ja_existia: ja_existiam.contains(&arquivo.indice),
        });
        Detalhe {
            arquivos: arquivos.collect(),
            pedacos: self.mapa(CELULAS_DO_DETALHE.min(ficha.total_pedacos as usize)),
            total_pedacos: ficha.total_pedacos,
            tamanho_pedaco: ficha.tamanho_pedaco,
            trackers: ficha.trackers,
            magnet: ficha.magnet,
        }
    }
}

/// Arquivos da prévia que a escolha inclui. `None` são todos.
pub fn escolhidos<'a>(
    previa: &'a Previa,
    escolha: Option<&'a [usize]>,
) -> impl Iterator<Item = &'a ArquivoPrevia> {
    previa
        .arquivos
        .iter()
        .filter(move |arquivo| escolha.is_none_or(|indices| indices.contains(&arquivo.indice)))
}

fn agora() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |desde| desde.as_secs())
}
