#!/usr/bin/env python3
"""Lista as dependências e as licenças delas a partir do `cargo metadata`.

python3 scripts/licencas.py             regrava licencas-terceiros.md
python3 scripts/licencas.py --confere   falha se o arquivo está velho ou há licença fora do deny.toml
python3 scripts/licencas.py --textos A  junta em A os textos de licença, para acompanhar os binários
"""
import json
import re
import subprocess
import sys
from pathlib import Path

RAIZ = Path(__file__).resolve().parent.parent
LISTA = RAIZ / "licencas-terceiros.md"

CABECALHO = """# Licenças de terceiros

Gerado por `python3 scripts/licencas.py` a partir do `cargo metadata`; não editar à mão. Inclui o que só é usado em teste e em outros sistemas.

## Fontes e ícones embutidos

| Item | Licença | Texto |
|---|---|---|
| Bricolage Grotesque | OFL-1.1 | `assets/fontes/OFL-bricolage-grotesque.txt` |
| Instrument Sans | OFL-1.1 | `assets/fontes/OFL-instrument-sans.txt` |
| JetBrains Mono | OFL-1.1 | `assets/fontes/OFL-jetbrains-mono.txt` |
| Phosphor Icons | MIT | `assets/icones/LICENSE-phosphor.txt` |

## Crates

| Crate | Versão | Licença |
|---|---|---|
"""


def permitidas() -> set[str]:
    texto = (RAIZ / "deny.toml").read_text(encoding="utf-8")
    bloco = re.search(r"^allow = \[(.*?)^\]", texto, re.M | re.S)
    if not bloco:
        sys.exit("licencas: deny.toml sem a lista `allow`")
    sem_comentario = re.sub(r"#.*", "", bloco.group(1))
    return set(re.findall(r'"([^"]+)"', sem_comentario))


def aceita(expressao: str, lista: set[str]) -> bool:
    """Diz se a expressão SPDX pode ser cumprida só com licenças da lista."""
    pedacos = re.findall(r"\(|\)|[^\s()]+", expressao.replace("/", " OR "))

    def ou() -> bool:
        vale = e()
        while pedacos and pedacos[0] == "OR":
            pedacos.pop(0)
            vale = e() or vale
        return vale

    def e() -> bool:
        vale = termo()
        while pedacos and pedacos[0] == "AND":
            pedacos.pop(0)
            vale = termo() and vale
        return vale

    def termo() -> bool:
        pedaco = pedacos.pop(0)
        if pedaco == "(":
            vale = ou()
            pedacos.pop(0)
            return vale
        if pedacos and pedacos[0] == "WITH":
            pedaco = f"{pedaco} {pedacos.pop(0)} {pedacos.pop(0)}"
        return pedaco in lista

    return ou()


def conferir_a_conta() -> None:
    lista = {"MIT", "Apache-2.0 WITH LLVM-exception"}
    assert aceita("MIT OR GPL-3.0", lista)
    assert aceita("GPL-3.0/MIT", lista)
    assert not aceita("MIT AND GPL-3.0", lista)
    assert not aceita("(MIT OR Apache-2.0) AND OFL-1.1", lista)
    assert aceita("Apache-2.0 WITH LLVM-exception", lista)
    assert not aceita("Apache-2.0", lista)


def dependencias() -> list[dict]:
    saida = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=RAIZ, check=True, capture_output=True, encoding="utf-8",
    ).stdout
    dados = json.loads(saida)
    nossas = set(dados["workspace_members"])
    outras = [p for p in dados["packages"] if p["id"] not in nossas]
    return sorted(outras, key=lambda p: (p["name"], p["version"]))


def gerar(pacotes: list[dict]) -> str:
    linhas = []
    for p in pacotes:
        # Sem `source` é crate em caminho local: a cópia alterada de terceiros/.
        nome = p["name"] if p["source"] else f"{p['name']} (cópia alterada, ver NOTICE)"
        linhas.append(f"| {nome} | {p['version']} | {p['license']} |")
    return CABECALHO + "\n".join(linhas) + "\n"


def textos(pacotes: list[dict]) -> str:
    quem: dict[str, list[str]] = {}
    sem_texto = []
    for p in pacotes:
        pasta = Path(p["manifest_path"]).parent
        arquivos = [a for a in sorted(pasta.iterdir())
                    if a.is_file() and re.match(r"(?i)(licen[cs]e|copying|notice|unlicense)", a.name)]
        nome = f"{p['name']} {p['version']}"
        if not arquivos:
            sem_texto.append(f"{nome} ({p['license']})")
        for arquivo in arquivos:
            quem.setdefault(arquivo.read_text(encoding="utf-8", errors="replace").strip(), []).append(nome)
    blocos = [f"Usado por: {', '.join(nomes)}\n\n{texto}" for texto, nomes in quem.items()]
    blocos.append("Publicadas sem arquivo de licença:\n\n" + "\n".join(sem_texto))
    for arquivo in sorted(RAIZ.glob("assets/*/*.txt")):
        blocos.append(f"Usado por: {arquivo.name}\n\n{arquivo.read_text(encoding='utf-8').strip()}")
    return ("\n\n" + "=" * 100 + "\n\n").join(blocos) + "\n"


def main() -> None:
    opcao = sys.argv[1:]
    conferir_a_conta()
    pacotes = dependencias()
    if opcao[:1] == ["--textos"] and len(opcao) == 2:
        Path(opcao[1]).write_text(textos(pacotes), encoding="utf-8")
        return
    lista = permitidas()
    fora = [f"{p['name']} {p['version']}: {p['license']}" for p in pacotes
            if not p["license"] or not aceita(p["license"], lista)]
    if fora:
        sys.exit("licencas: fora da lista do deny.toml:\n" + "\n".join(fora))
    novo = gerar(pacotes)
    if not opcao:
        LISTA.write_bytes(novo.encode("utf-8"))
    elif opcao != ["--confere"]:
        sys.exit(__doc__)
    elif not LISTA.exists() or LISTA.read_text(encoding="utf-8") != novo:
        sys.exit("licencas: licencas-terceiros.md está velho; rode python3 scripts/licencas.py")
    print(f"licencas: {len(pacotes)} dependências, todas com licença permitida")


if __name__ == "__main__":
    main()
