//! Teste, demonstração e script só montam rede em 127.0.0.1, sem DHT, LSD nem UPnP.
//! A conferência é sobre o código-fonte: é o que pega o teste novo antes de ele sair para a rede.
#![allow(clippy::unwrap_used, reason = "código de teste")]

use std::path::{Path, PathBuf};

fn files(dir: &Path, extension: &str, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, extension, found);
        } else if path.extension().is_some_and(|e| e == extension) {
            found.push(path);
        }
    }
}

/// O que no código Rust de teste tira a rede de `Network::local_only`.
fn violations(code: &str) -> Vec<String> {
    // Sem espaços, a quebra de linha do rustfmt não esconde nada.
    let joined: String = code.chars().filter(|c| !c.is_whitespace()).collect();
    let forbidden = [
        "Network::public",
        "Network{",
        "dht:true",
        "lsd:true",
        "upnp:true",
        ".dht=",
        ".lsd=",
        ".upnp=",
        ".listen=",
    ];
    let mut found: Vec<String> = forbidden
        .iter()
        .filter(|forbidden| joined.contains(*forbidden))
        .map(|forbidden| (*forbidden).to_owned())
        .collect();
    // `open` sem rede usa a guardada, que no primeiro uso é a pública.
    for call in joined.split("Engine::open(").skip(1) {
        let arguments = call.split(".await").next().unwrap_or(call);
        if arguments.split([',', ')']).any(|a| a == "None") {
            found.push("Engine::open(.., None)".to_owned());
        }
    }
    if joined.contains("CARGO_BIN_EXE_seedpace") && !joined.contains("\"--local-only\"") {
        found.push("binário sem --local-only".to_owned());
    }
    found
}

#[test]
fn nenhum_teste_monta_rede_fora_de_so_local() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut sources = Vec::new();
    // Só quem depende do motor alcança a rede. Os outros dois são garantidos pelo Cargo.
    for name in ["engine", "cli", "app"] {
        files(&crates.join(name), "rs", &mut sources);
    }
    for name in ["ui", "core"] {
        let manifest = std::fs::read_to_string(crates.join(name).join("Cargo.toml")).unwrap();
        assert!(!manifest.contains("seedpace-engine"), "{name}");
        assert!(!manifest.contains("librqbit"), "{name}");
    }
    let mut checked = 0;
    for source in sources {
        // Este arquivo cita os proibidos.
        if source.ends_with("tests/hygiene.rs") {
            continue;
        }
        let code = std::fs::read_to_string(&source).unwrap();
        let is_test = source
            .components()
            .any(|part| part.as_os_str() == "tests" || part.as_os_str() == "examples");
        let section = match is_test {
            true => Some(code.as_str()),
            // No código do produto, só os módulos de teste.
            false => code.split_once("#[cfg(test)]").map(|(_, test)| test),
        };
        if let Some(section) = section {
            checked += 1;
            assert_eq!(
                violations(section),
                Vec::<String>::new(),
                "{}",
                source.display()
            );
        }
    }
    assert!(checked > 10, "a varredura achou só {checked} arquivos");
}

#[test]
fn todo_script_abre_o_seedpace_so_local() {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    let mut sources = Vec::new();
    files(&scripts, "sh", &mut sources);
    let mut calls = 0;
    for source in sources {
        let text = std::fs::read_to_string(&source)
            .unwrap()
            .replace("\r\n", "\n")
            .replace("\\\n", " ");
        for line in text.lines().filter(|l| l.contains("$binarios/seedpace")) {
            calls += 1;
            // `create` não abre o motor.
            let no_engine = line.contains(" create ");
            assert!(
                no_engine || line.contains("--local-only"),
                "{}: {line}",
                source.display()
            );
        }
    }
    assert!(calls > 0, "nenhuma chamada achada nos scripts");
}

#[test]
fn a_varredura_pega_cada_jeito_de_sair_para_a_rede() {
    for bad in [
        "Engine::open(&state, None).await",
        "Engine::open(\n    &state,\n    None,\n)\n.await",
        "Some(Network::public(0))",
        "Network { dht: true, ..r }",
        "config.network.upnp = true;",
        "env!(\"CARGO_BIN_EXE_seedpace\")",
    ] {
        assert!(!violations(bad).is_empty(), "{bad}");
    }
    let good = "Engine::open(&state, Some(Network::local_only(4252))).await; let a = None;";
    assert_eq!(violations(good), Vec::<String>::new());
}
