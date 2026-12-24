//! Confere o destino antes de a librqbit abrir qualquer arquivo: ela corta e sobrescreve sem avisar.

use std::{
    collections::HashSet,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::SystemTime,
};

use seedpace_core::{Error, PreviewFile};

/// Arquivo do torrent que já está no destino.
pub struct Existente {
    pub index: usize,
    pub vazio: bool,
    path: PathBuf,
}

/// Vale para todos os arquivos do torrent, não só os escolhidos: a librqbit abre todos.
/// Devolve os que já existem. Quem chama decide se eles precisam de confirmação.
///
/// # Errors
/// `PathRejected` se um link simbólico leva para fora de `dir` e `FileLarger` se algum seria cortado.
pub fn conferir(
    dir: &Path,
    destination: &Path,
    files: &[PreviewFile],
) -> Result<Vec<Existente>, Error> {
    let mut existing = Vec::new();
    for arquivo in files {
        let path = destination.join(&arquivo.path);
        recusar_link_para_fora(dir, &path)?;
        let dados = match std::fs::metadata(&path) {
            Ok(dados) => dados,
            Err(error) if nao_existe(&error) => continue,
            Err(error) => return Err(Error::Disk(format!("{}: {error}", path.display()))),
        };
        if dados.len() > arquivo.size && dados.is_file() {
            return Err(Error::FileLarger { path });
        }
        existing.push(Existente {
            index: arquivo.index,
            vazio: dados.len() == 0,
            path,
        });
    }
    Ok(existing)
}

/// # Errors
/// `DestinationOccupied` se sobrou algum arquivo que a pessoa não confirmou.
pub fn recusar_sem_confirmacao(existing: Vec<Existente>) -> Result<(), Error> {
    if existing.is_empty() {
        return Ok(());
    }
    let existing = existing
        .into_iter()
        .map(|existente| existente.path)
        .collect();
    Err(Error::DestinationOccupied { existing })
}

/// O caminho com os links já resolvidos, até onde ele existe: um link não dá outro nome ao mesmo arquivo.
pub fn resolvido(path: &Path) -> PathBuf {
    path.ancestors()
        .find_map(|existente| {
            let real = existente.canonicalize().ok()?;
            let resto = path.strip_prefix(existente).ok()?;
            Some(real.components().chain(resto.components()).collect())
        })
        .unwrap_or_else(|| path.to_owned())
}

fn nao_existe(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn recusar_link_para_fora(dir: &Path, path: &Path) -> Result<(), Error> {
    let trechos = path
        .ancestors()
        .take_while(|trecho| *trecho != dir && trecho.starts_with(dir));
    for trecho in trechos {
        if !trecho.is_symlink() {
            continue;
        }
        // Link quebrado também é recusado: abrir para escrita criaria o arquivo lá fora.
        let fica_dentro = trecho
            .canonicalize()
            .is_ok_and(|real| real.starts_with(dir));
        if !fica_dentro {
            return Err(Error::PathRejected {
                name: trecho.display().to_string(),
                reason: "é um link simbólico que sai da pasta escolhida".to_owned(),
            });
        }
    }
    Ok(())
}

/// Apaga os arquivos dados e as pastas do torrent que ficarem vazias. Devolve o que não saiu, com o motivo.
/// `solto` é o torrent de um arquivo só: o destino dele é a pasta da pessoa e nunca é apagado.
pub fn apagar<'a>(
    dir: &Path,
    destination: &Path,
    files: impl Iterator<Item = &'a PreviewFile>,
    solto: bool,
) -> Vec<(PathBuf, String)> {
    let mut remaining = Vec::new();
    let mut pastas = HashSet::new();
    for arquivo in files {
        let path = destination.join(&arquivo.path);
        // A pasta pode ter virado um link depois que o torrent entrou na lista.
        let apagado = recusar_link_para_fora(dir, &path).and_then(|()| {
            // Arquivo que cresceu não é o que foi baixado: alguém o trocou ou editou.
            if std::fs::metadata(&path)
                .is_ok_and(|dados| dados.is_file() && dados.len() > arquivo.size)
            {
                let reason = "é maior que o arquivo do torrent; não é o que foi baixado";
                return Err(Error::Disk(reason.to_owned()));
            }
            match std::fs::remove_file(&path) {
                Err(error) if !nao_existe(&error) => Err(Error::Disk(error.to_string())),
                _ => Ok(()),
            }
        });
        match apagado {
            Ok(()) => pastas.extend(arquivo.path.ancestors().skip(1)),
            Err(Error::Disk(reason) | Error::PathRejected { reason, .. }) => {
                remaining.push((path, reason));
            }
            Err(error) => remaining.push((path, error.to_string())),
        }
    }
    let mut pastas: Vec<_> = pastas
        .into_iter()
        .filter(|relativa| !solto || !relativa.as_os_str().is_empty())
        .collect();
    pastas.sort_by_key(|relativa| std::cmp::Reverse(relativa.components().count()));
    for relativa in pastas {
        // `remove_dir` recusa pasta com conteúdo: o que é da pessoa fica.
        std::fs::remove_dir(destination.join(relativa)).ok();
    }
    remaining
}

/// Espera o disco confirmar os arquivos escritos desde `inicio`. A librqbit só faz isso com o mapa de pedaços.
///
/// # Errors
/// No primeiro arquivo que o disco não confirmou, inclusive o que sumiu: a librqbit cria todos.
pub fn sincronizar(caminhos: &[PathBuf], inicio: SystemTime) -> std::io::Result<()> {
    for path in caminhos {
        if std::fs::metadata(path)?.modified()? >= inicio {
            // O Windows só confirma arquivo aberto para escrita.
            std::fs::OpenOptions::new()
                .write(true)
                .open(path)?
                .sync_all()?;
        }
    }
    Ok(())
}

/// Caminho absoluto e sem links da pasta escolhida.
///
/// # Errors
/// `Disk` se ela não existe, não é pasta ou não dá para escrever em UTF-8, que é como a librqbit a recebe.
pub fn pasta_escolhida(dir: &Path) -> Result<PathBuf, Error> {
    let falha = |reason: String| Error::Disk(format!("{}: {reason}", dir.display()));
    let real = dir
        .canonicalize()
        .map_err(|error| falha(error.to_string()))?;
    if !real.is_dir() {
        return Err(falha("não é uma pasta".to_owned()));
    }
    if real.to_str().is_none() {
        return Err(falha("não é um caminho em UTF-8".to_owned()));
    }
    Ok(real)
}
