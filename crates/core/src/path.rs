//! Todo nome que vem de dentro de um torrent passa por aqui antes de virar caminho no disco.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use icu_normalizer::DecomposingNormalizerBorrowed;

use crate::contrato::{Error, Preview};

const MAX_BYTES: usize = 255;

/// Regras de nome do sistema de arquivos. Vêm por parâmetro para as do Windows serem testadas em qualquer lugar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regras {
    windows: bool,
}

impl Regras {
    pub const fn unix() -> Self {
        Self { windows: false }
    }

    pub const fn windows() -> Self {
        Self { windows: true }
    }

    pub const fn deste_sistema() -> Self {
        Self {
            windows: cfg!(windows),
        }
    }
}

/// Aceita só um nome que fique dentro da pasta em que for criado.
///
/// # Errors
/// `Error::PathRejected` com o nome e o motivo.
pub fn validar(name: &str, regras: Regras) -> Result<(), Error> {
    let Some(reason) = motivo_da_recusa(name, regras) else {
        return Ok(());
    };
    Err(Error::PathRejected {
        name: name.to_owned(),
        reason: reason.to_owned(),
    })
}

fn motivo_da_recusa(name: &str, regras: Regras) -> Option<&'static str> {
    if name.is_empty() {
        return Some("está vazio");
    }
    if matches!(name, "." | "..") {
        return Some("sai da pasta do torrent");
    }
    if name.contains(['/', '\\']) {
        return Some("tem separador de pasta");
    }
    if name.contains(char::is_control) {
        return Some("tem caractere de controle");
    }
    if name.len() > MAX_BYTES {
        return Some("passa de 255 bytes");
    }
    if !regras.windows {
        return None;
    }
    if name.contains([':', '<', '>', '"', '|', '?', '*']) {
        return Some("tem caractere que o Windows não aceita");
    }
    if name.ends_with(['.', ' ']) {
        return Some("termina com ponto ou espaço, o que o Windows não aceita");
    }
    if reservado_no_windows(name) {
        return Some("é reservado pelo Windows");
    }
    None
}

/// `NUL.txt` também é o dispositivo `NUL`.
fn reservado_no_windows(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(port) = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut letras = port.chars();
    matches!(letras.next(), Some('1'..='9' | '¹' | '²' | '³')) && letras.next().is_none()
}

/// Junta os componentes de um arquivo do torrent, validando cada um.
///
/// # Errors
/// `Error::PathRejected` no primeiro nome perigoso, ou se não houver nenhum.
pub fn relativo<Nome: AsRef<str>>(componentes: &[Nome], regras: Regras) -> Result<PathBuf, Error> {
    if componentes.is_empty() {
        validar("", regras)?;
    }
    let mut path = PathBuf::new();
    for componente in componentes {
        validar(componente.as_ref(), regras)?;
        path.push(componente.as_ref());
    }
    Ok(path)
}

/// Pasta final do torrent: `<pasta>/<nome>` quando ele tem pasta própria, `<pasta>` quando é um arquivo solto.
pub fn destino(dir: &Path, previa: &Preview) -> PathBuf {
    match &previa.root {
        Some(root) => dir.join(root),
        None => dir.to_owned(),
    }
}

/// O que o disco considera o mesmo nome: macOS e Windows não diferenciam maiúsculas,
/// e o macOS também não diferencia acento composto de decomposto.
fn chave(path: &Path) -> String {
    // Minúscula e depois maiúscula: só uma delas não iguala "ẞ" e "SS", nem os dois sigmas.
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&path.to_string_lossy())
        .to_lowercase()
        .to_uppercase()
}

/// Primeiro caminho que cairia no mesmo arquivo de um anterior da lista.
pub fn repetido(caminhos: &[PathBuf]) -> Option<&Path> {
    let mut vistos = HashSet::new();
    caminhos
        .iter()
        .find(|path| !vistos.insert(chave(path)))
        .map(PathBuf::as_path)
}

/// Primeiro caminho de `novos` que cairia no mesmo arquivo de um de `ocupados`.
pub fn conflito<'a>(novos: &'a [PathBuf], ocupados: &[PathBuf]) -> Option<&'a Path> {
    let ocupados: HashSet<_> = ocupados.iter().map(|path| chave(path)).collect();
    novos
        .iter()
        .find(|novo| ocupados.contains(&chave(novo)))
        .map(PathBuf::as_path)
}

/// Se, para o disco, os dois são o mesmo lugar ou um fica dentro do outro.
pub fn se_cruzam(um: &Path, outro: &Path) -> bool {
    let (um, outro) = (PathBuf::from(chave(um)), PathBuf::from(chave(outro)));
    um.starts_with(&outro) || outro.starts_with(&um)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contrato::Id;

    const AMBAS: [Regras; 2] = [Regras::unix(), Regras::windows()];

    fn aceita(name: &str, regras: Regras) -> bool {
        validar(name, regras).is_ok()
    }

    #[test]
    fn recusa_em_todos_os_sistemas() {
        let longo = "a".repeat(256);
        let perigosos = [
            "",
            ".",
            "..",
            "a/b",
            "/etc",
            "a\\b",
            "\\\\servidor",
            "a\nb",
            "a\0b",
            "a\u{7f}",
            &longo,
        ];
        for name in perigosos {
            for regras in AMBAS {
                assert!(!aceita(name, regras), "{name:?} com {regras:?}");
            }
        }
    }

    #[test]
    fn limite_e_em_bytes_e_nao_em_letras() {
        assert!(aceita(&"a".repeat(255), Regras::unix()));
        assert!(!aceita(&"é".repeat(128), Regras::unix()));
    }

    #[test]
    fn regras_do_windows_so_valem_no_windows() {
        let so_no_unix = [
            "C:", "a: b.txt", "E.T.", "fim ", "CON", "nul", "NUL.txt", "aux .log", "COM1",
            "lpt9.dat", "COM¹", "o que?", "a*b", "a|b", "<a>", "\"a\"",
        ];
        for name in so_no_unix {
            assert!(aceita(name, Regras::unix()), "{name:?} no unix");
            assert!(!aceita(name, Regras::windows()), "{name:?} no windows");
        }
    }

    #[test]
    fn nomes_comuns_passam_em_todos_os_sistemas() {
        let comuns = [
            "leia-me.txt",
            "São João 2025",
            ".oculto",
            "CONTO.txt",
            "COM10",
            "...a",
            "..b",
            "日本.iso",
        ];
        for name in comuns {
            for regras in AMBAS {
                assert!(aceita(name, regras), "{name:?} com {regras:?}");
            }
        }
    }

    #[test]
    fn recusa_diz_o_nome_e_o_motivo() {
        let error = relativo(&["fotos", ".."], Regras::unix()).unwrap_err();
        assert_eq!(
            error.to_string(),
            "torrent recusado: o nome \"..\" sai da pasta do torrent"
        );
    }

    #[test]
    fn relativo_junta_componentes_validos() {
        let path = relativo(&["E.T.", "a: b.txt"], Regras::unix()).unwrap();
        assert_eq!(path, Path::new("E.T.").join("a: b.txt"));
    }

    #[test]
    fn relativo_sem_componente_e_recusado() {
        assert!(relativo::<&str>(&[], Regras::unix()).is_err());
    }

    fn previa(root: Option<&str>) -> Preview {
        Preview {
            id: Id([0; 20]),
            name: "x".into(),
            total: 0,
            root: root.map(Into::into),
            files: vec![],
        }
    }

    #[test]
    fn torrent_com_pasta_vai_para_a_subpasta_dele() {
        let dir = Path::new("Downloads");
        assert_eq!(destino(dir, &previa(Some("album"))), dir.join("album"));
    }

    #[test]
    fn torrent_de_arquivo_solto_vai_direto_para_a_pasta() {
        let dir = Path::new("Downloads");
        assert_eq!(destino(dir, &previa(None)), dir);
    }

    #[test]
    fn conflito_ignora_maiusculas() {
        let novos = [
            PathBuf::from("d/outro.txt"),
            PathBuf::from("d/ÁUDIO/Leia-Me.TXT"),
        ];
        let ocupados = [PathBuf::from("d/áudio/leia-me.txt")];
        assert_eq!(conflito(&novos, &ocupados), Some(novos[1].as_path()));
    }

    /// Pares que o APFS, conferido com arquivos de verdade, trata como o mesmo nome.
    #[test]
    fn conflito_ignora_o_que_o_disco_ignora() {
        let peers = [
            ("caf\u{e9}", "cafe\u{301}"),
            ("CAF\u{c9}", "cafe\u{301}"),
            ("stra\u{df}e", "STRASSE"),
            ("\u{1e9e}", "ss"),
            ("ΟΣ", "οσ"),
            ("ος", "οσ"),
            ("\u{212a}", "k"),
        ];
        for (um, outro) in peers {
            let (novo, ocupado) = ([PathBuf::from(um)], [PathBuf::from(outro)]);
            assert!(conflito(&novo, &ocupado).is_some(), "{um} e {outro}");
        }
    }

    #[test]
    fn caminhos_diferentes_nao_conflitam() {
        let novos = [PathBuf::from("d/a/leia-me.txt")];
        let ocupados = [PathBuf::from("d/b/leia-me.txt")];
        assert_eq!(conflito(&novos, &ocupados), None);
    }

    #[test]
    fn lugares_se_cruzam_quando_um_contem_o_outro_como_o_disco_ve() {
        let casos = [
            ("d/Fotos", "d/fotos", true),
            ("d/fotos", "d/fotos/dia 1", true),
            ("d/fotos/dia 1", "d/fotos", true),
            ("d/fotos", "d/fotos-da-serra", false),
            ("d/fotos", "e/fotos", false),
        ];
        for (um, outro, esperado) in casos {
            let cruzam = se_cruzam(Path::new(um), Path::new(outro));
            assert_eq!(cruzam, esperado, "{um} e {outro}");
        }
    }
}
