//! Todo nome que vem de dentro de um torrent passa por aqui antes de virar caminho no disco.

use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

use icu_normalizer::DecomposingNormalizerBorrowed;

use crate::contrato::{Erro, Previa};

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
/// `Erro::CaminhoRecusado` com o nome e o motivo.
pub fn validar(nome: &str, regras: Regras) -> Result<(), Erro> {
    let Some(motivo) = motivo_da_recusa(nome, regras) else {
        return Ok(());
    };
    Err(Erro::CaminhoRecusado {
        nome: nome.to_owned(),
        motivo: motivo.to_owned(),
    })
}

fn motivo_da_recusa(nome: &str, regras: Regras) -> Option<&'static str> {
    if nome.is_empty() {
        return Some("está vazio");
    }
    if matches!(nome, "." | "..") {
        return Some("sai da pasta do torrent");
    }
    if nome.contains(['/', '\\']) {
        return Some("tem separador de pasta");
    }
    if nome.contains(char::is_control) {
        return Some("tem caractere de controle");
    }
    if nome.len() > MAX_BYTES {
        return Some("passa de 255 bytes");
    }
    if !regras.windows {
        return None;
    }
    if nome.contains([':', '<', '>', '"', '|', '?', '*']) {
        return Some("tem caractere que o Windows não aceita");
    }
    if nome.ends_with(['.', ' ']) {
        return Some("termina com ponto ou espaço, o que o Windows não aceita");
    }
    if reservado_no_windows(nome) {
        return Some("é reservado pelo Windows");
    }
    None
}

/// `NUL.txt` também é o dispositivo `NUL`.
fn reservado_no_windows(nome: &str) -> bool {
    let base = nome
        .split('.')
        .next()
        .unwrap_or(nome)
        .trim_end()
        .to_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    let Some(porta) = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"))
    else {
        return false;
    };
    let mut letras = porta.chars();
    matches!(letras.next(), Some('1'..='9' | '¹' | '²' | '³')) && letras.next().is_none()
}

/// Junta os componentes de um arquivo do torrent, validando cada um.
///
/// # Errors
/// `Erro::CaminhoRecusado` no primeiro nome perigoso, ou se não houver nenhum.
pub fn relativo<Nome: AsRef<str>>(componentes: &[Nome], regras: Regras) -> Result<PathBuf, Erro> {
    if componentes.is_empty() {
        validar("", regras)?;
    }
    let mut caminho = PathBuf::new();
    for componente in componentes {
        validar(componente.as_ref(), regras)?;
        caminho.push(componente.as_ref());
    }
    Ok(caminho)
}

/// Pasta final do torrent: `<pasta>/<nome>` quando ele tem pasta própria, `<pasta>` quando é um arquivo solto.
pub fn destino(pasta: &Path, previa: &Previa) -> PathBuf {
    match &previa.raiz {
        Some(raiz) => pasta.join(raiz),
        None => pasta.to_owned(),
    }
}

/// O que o disco considera o mesmo nome: macOS e Windows não diferenciam maiúsculas,
/// e o macOS também não diferencia acento composto de decomposto.
fn chave(caminho: &Path) -> String {
    // Minúscula e depois maiúscula: só uma delas não iguala "ẞ" e "SS", nem os dois sigmas.
    DecomposingNormalizerBorrowed::new_nfd()
        .normalize(&caminho.to_string_lossy())
        .to_lowercase()
        .to_uppercase()
}

/// Primeiro caminho que cairia no mesmo arquivo de um anterior da lista.
pub fn repetido(caminhos: &[PathBuf]) -> Option<&Path> {
    let mut vistos = HashSet::new();
    caminhos
        .iter()
        .find(|caminho| !vistos.insert(chave(caminho)))
        .map(PathBuf::as_path)
}

/// Primeiro caminho de `novos` que cairia no mesmo arquivo de um de `ocupados`.
pub fn conflito<'a>(novos: &'a [PathBuf], ocupados: &[PathBuf]) -> Option<&'a Path> {
    let ocupados: HashSet<_> = ocupados.iter().map(|caminho| chave(caminho)).collect();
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

    fn aceita(nome: &str, regras: Regras) -> bool {
        validar(nome, regras).is_ok()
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
        for nome in perigosos {
            for regras in AMBAS {
                assert!(!aceita(nome, regras), "{nome:?} com {regras:?}");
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
        for nome in so_no_unix {
            assert!(aceita(nome, Regras::unix()), "{nome:?} no unix");
            assert!(!aceita(nome, Regras::windows()), "{nome:?} no windows");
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
        for nome in comuns {
            for regras in AMBAS {
                assert!(aceita(nome, regras), "{nome:?} com {regras:?}");
            }
        }
    }

    #[test]
    fn recusa_diz_o_nome_e_o_motivo() {
        let erro = relativo(&["fotos", ".."], Regras::unix()).unwrap_err();
        assert_eq!(
            erro.to_string(),
            "torrent recusado: o nome \"..\" sai da pasta do torrent"
        );
    }

    #[test]
    fn relativo_junta_componentes_validos() {
        let caminho = relativo(&["E.T.", "a: b.txt"], Regras::unix()).unwrap();
        assert_eq!(caminho, Path::new("E.T.").join("a: b.txt"));
    }

    #[test]
    fn relativo_sem_componente_e_recusado() {
        assert!(relativo::<&str>(&[], Regras::unix()).is_err());
    }

    fn previa(raiz: Option<&str>) -> Previa {
        Previa {
            id: Id([0; 20]),
            nome: "x".into(),
            total: 0,
            raiz: raiz.map(Into::into),
            arquivos: vec![],
        }
    }

    #[test]
    fn torrent_com_pasta_vai_para_a_subpasta_dele() {
        let pasta = Path::new("Downloads");
        assert_eq!(destino(pasta, &previa(Some("album"))), pasta.join("album"));
    }

    #[test]
    fn torrent_de_arquivo_solto_vai_direto_para_a_pasta() {
        let pasta = Path::new("Downloads");
        assert_eq!(destino(pasta, &previa(None)), pasta);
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
        let pares = [
            ("caf\u{e9}", "cafe\u{301}"),
            ("CAF\u{c9}", "cafe\u{301}"),
            ("stra\u{df}e", "STRASSE"),
            ("\u{1e9e}", "ss"),
            ("ΟΣ", "οσ"),
            ("ος", "οσ"),
            ("\u{212a}", "k"),
        ];
        for (um, outro) in pares {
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
