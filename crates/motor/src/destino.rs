//! Confere o destino antes de a librqbit abrir qualquer arquivo: ela corta e sobrescreve sem avisar.

use std::{
    io::ErrorKind,
    path::{Path, PathBuf},
};

use correnteza_nucleo::{ArquivoPrevia, Erro};

/// Vale para todos os arquivos do torrent, não só os escolhidos: a librqbit abre todos.
///
/// # Errors
/// `CaminhoRecusado` se um link simbólico leva para fora de `pasta`, `ArquivoMaior` se algum seria cortado
/// e `DestinoOcupado` se já existe arquivo e `usar_existentes` é falso.
pub fn conferir(
    pasta: &Path,
    destino: &Path,
    arquivos: &[ArquivoPrevia],
    usar_existentes: bool,
) -> Result<(), Erro> {
    let mut existentes = Vec::new();
    for arquivo in arquivos {
        let caminho = destino.join(&arquivo.caminho);
        recusar_link_para_fora(pasta, &caminho)?;
        let dados = match std::fs::metadata(&caminho) {
            Ok(dados) => dados,
            Err(erro) if nao_existe(&erro) => continue,
            Err(erro) => return Err(Erro::Disco(format!("{}: {erro}", caminho.display()))),
        };
        if dados.len() > arquivo.tamanho && dados.is_file() {
            return Err(Erro::ArquivoMaior { caminho });
        }
        existentes.push(caminho);
    }
    if existentes.is_empty() || usar_existentes {
        return Ok(());
    }
    Err(Erro::DestinoOcupado { existentes })
}

fn nao_existe(erro: &std::io::Error) -> bool {
    matches!(erro.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn recusar_link_para_fora(pasta: &Path, caminho: &Path) -> Result<(), Erro> {
    let trechos = caminho
        .ancestors()
        .take_while(|trecho| *trecho != pasta && trecho.starts_with(pasta));
    for trecho in trechos {
        if !trecho.is_symlink() {
            continue;
        }
        // Link quebrado também é recusado: abrir para escrita criaria o arquivo lá fora.
        let fica_dentro = trecho
            .canonicalize()
            .is_ok_and(|real| real.starts_with(pasta));
        if !fica_dentro {
            return Err(Erro::CaminhoRecusado {
                nome: trecho.display().to_string(),
                motivo: "é um link simbólico que sai da pasta escolhida".to_owned(),
            });
        }
    }
    Ok(())
}

/// Caminho absoluto e sem links da pasta escolhida.
///
/// # Errors
/// `Disco` se ela não existe ou não é pasta.
pub fn pasta_escolhida(pasta: &Path) -> Result<PathBuf, Erro> {
    let falha = |motivo: String| Erro::Disco(format!("{}: {motivo}", pasta.display()));
    let real = pasta
        .canonicalize()
        .map_err(|erro| falha(erro.to_string()))?;
    if !real.is_dir() {
        return Err(falha("não é uma pasta".to_owned()));
    }
    Ok(real)
}
