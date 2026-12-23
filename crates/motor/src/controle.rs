//! Lê os fatos de cada torrent e monta o `Retrato`.

use std::{
    path::PathBuf,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use correnteza_nucleo::{
    ArquivoPrevia, Previa, Resumo,
    estado::{Fatos, Intencao},
    fila,
};

use crate::rqbit::{Leitura, Punho};

pub struct Item {
    pub punho: Punho,
    pub previa: Previa,
    pub destino: PathBuf,
    pub intencao: Intencao,
    /// Só dos arquivos escolhidos.
    pub tamanho: u64,
    pub enviado: u64,
    /// Última leitura do contador da librqbit. Ver `fila::acumular`.
    pub ultimo_enviado: u64,
    pub adicionado_em: u64,
    pub concluido_em: Option<u64>,
}

impl Item {
    pub fn novo(
        punho: Punho,
        previa: Previa,
        destino: PathBuf,
        arquivos: Option<&[usize]>,
        parado: bool,
    ) -> Self {
        let tamanho = escolhidos(&previa, arquivos)
            .map(|arquivo| arquivo.tamanho)
            .sum();
        Self {
            punho,
            previa,
            destino,
            intencao: if parado {
                Intencao::PausadoPelaPessoa
            } else {
                Intencao::Rodar
            },
            tamanho,
            enviado: 0,
            ultimo_enviado: 0,
            adicionado_em: agora(),
            concluido_em: None,
        }
    }

    /// Caminho final de cada arquivo do torrent.
    pub fn caminhos(&self) -> impl Iterator<Item = PathBuf> {
        self.previa
            .arquivos
            .iter()
            .map(|arquivo| self.destino.join(&arquivo.caminho))
    }

    pub fn resumir(&mut self, ordem: u32) -> Resumo {
        let Leitura {
            situacao,
            concluido,
            baixado,
            enviado,
            descida,
            subida,
            pares,
        } = self.punho.ler();
        (self.enviado, self.ultimo_enviado) =
            fila::acumular(self.enviado, self.ultimo_enviado, enviado);
        if concluido && self.concluido_em.is_none() {
            self.concluido_em = Some(agora());
        }
        let fatos = Fatos {
            id: self.previa.id,
            situacao,
            concluido,
            intencao: self.intencao,
            enviado: self.enviado,
            tamanho: self.tamanho,
        };
        let baixado = baixado.min(self.tamanho);
        let falta = self.tamanho - baixado;
        Resumo {
            id: fatos.id,
            nome: self.previa.nome.clone(),
            pasta: self.destino.clone(),
            estado: fatos.estado(),
            erro: fatos.erro().map(ToOwned::to_owned),
            aguarda_escolha: false,
            tamanho: self.tamanho,
            baixado,
            enviado: self.enviado,
            descida,
            subida,
            resta: falta
                .checked_div(descida)
                .filter(|_| !concluido)
                .map(Duration::from_secs),
            pares,
            ordem,
            canal: Vec::new(),
            adicionado_em: self.adicionado_em,
            concluido_em: self.concluido_em,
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
