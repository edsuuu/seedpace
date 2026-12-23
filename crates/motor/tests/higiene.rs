//! Teste, demonstração e script só montam rede em 127.0.0.1, sem DHT, LSD nem UPnP.
//! A conferência é sobre o código-fonte: é o que pega o teste novo antes de ele sair para a rede.
#![allow(clippy::unwrap_used, reason = "código de teste")]

use std::path::{Path, PathBuf};

fn arquivos(pasta: &Path, extensao: &str, achados: &mut Vec<PathBuf>) {
    for entrada in std::fs::read_dir(pasta).into_iter().flatten() {
        let caminho = entrada.unwrap().path();
        if caminho.is_dir() {
            arquivos(&caminho, extensao, achados);
        } else if caminho.extension().is_some_and(|e| e == extensao) {
            achados.push(caminho);
        }
    }
}

/// O que no código Rust de teste tira a rede de `Rede::so_local`.
fn violacoes(codigo: &str) -> Vec<String> {
    // Sem espaços, a quebra de linha do rustfmt não esconde nada.
    let junto: String = codigo.chars().filter(|c| !c.is_whitespace()).collect();
    let proibidos = [
        "Rede::publica",
        "Rede{",
        "dht:true",
        "lsd:true",
        "upnp:true",
        ".dht=",
        ".lsd=",
        ".upnp=",
        ".escuta=",
    ];
    let mut achadas: Vec<String> = proibidos
        .iter()
        .filter(|proibido| junto.contains(*proibido))
        .map(|proibido| (*proibido).to_owned())
        .collect();
    // `abrir` sem rede usa a guardada, que no primeiro uso é a pública.
    for chamada in junto.split("Motor::abrir(").skip(1) {
        let argumentos = chamada.split(".await").next().unwrap_or(chamada);
        if argumentos.split([',', ')']).any(|a| a == "None") {
            achadas.push("Motor::abrir(.., None)".to_owned());
        }
    }
    if junto.contains("CARGO_BIN_EXE_correnteza") && !junto.contains("\"--so-local\"") {
        achadas.push("binário sem --so-local".to_owned());
    }
    achadas
}

#[test]
fn nenhum_teste_monta_rede_fora_de_so_local() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let mut fontes = Vec::new();
    // Só quem depende do motor alcança a rede. Os outros dois são garantidos pelo Cargo.
    for nome in ["motor", "cli", "app"] {
        arquivos(&crates.join(nome), "rs", &mut fontes);
    }
    for nome in ["tela", "nucleo"] {
        let manifesto = std::fs::read_to_string(crates.join(nome).join("Cargo.toml")).unwrap();
        assert!(!manifesto.contains("correnteza-motor"), "{nome}");
        assert!(!manifesto.contains("librqbit"), "{nome}");
    }
    let mut conferidos = 0;
    for fonte in fontes {
        // Este arquivo cita os proibidos.
        if fonte.ends_with("tests/higiene.rs") {
            continue;
        }
        let codigo = std::fs::read_to_string(&fonte).unwrap();
        let de_teste = fonte
            .components()
            .any(|parte| parte.as_os_str() == "tests" || parte.as_os_str() == "examples");
        let trecho = match de_teste {
            true => Some(codigo.as_str()),
            // No código do produto, só os módulos de teste.
            false => codigo.split_once("#[cfg(test)]").map(|(_, teste)| teste),
        };
        if let Some(trecho) = trecho {
            conferidos += 1;
            assert_eq!(
                violacoes(trecho),
                Vec::<String>::new(),
                "{}",
                fonte.display()
            );
        }
    }
    assert!(
        conferidos > 10,
        "a varredura achou só {conferidos} arquivos"
    );
}

#[test]
fn todo_script_abre_o_correnteza_so_local() {
    let scripts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts");
    let mut fontes = Vec::new();
    arquivos(&scripts, "sh", &mut fontes);
    let mut chamadas = 0;
    for fonte in fontes {
        let texto = std::fs::read_to_string(&fonte)
            .unwrap()
            .replace("\\\n", " ");
        for linha in texto.lines().filter(|l| l.contains("$binarios/correnteza")) {
            chamadas += 1;
            // `criar` não abre o motor.
            let sem_motor = linha.contains(" criar ");
            assert!(
                sem_motor || linha.contains("--so-local"),
                "{}: {linha}",
                fonte.display()
            );
        }
    }
    assert!(chamadas > 0, "nenhuma chamada achada nos scripts");
}

#[test]
fn a_varredura_pega_cada_jeito_de_sair_para_a_rede() {
    for ruim in [
        "Motor::abrir(&estado, None).await",
        "Motor::abrir(\n    &estado,\n    None,\n)\n.await",
        "Some(Rede::publica(0))",
        "Rede { dht: true, ..r }",
        "config.rede.upnp = true;",
        "env!(\"CARGO_BIN_EXE_correnteza\")",
    ] {
        assert!(!violacoes(ruim).is_empty(), "{ruim}");
    }
    let bom = "Motor::abrir(&estado, Some(Rede::so_local(4252))).await; let a = None;";
    assert_eq!(violacoes(bom), Vec::<String>::new());
}
