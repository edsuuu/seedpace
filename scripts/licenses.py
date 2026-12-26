#!/usr/bin/env python3
"""Lista as dependências e as licenças delas a partir do `cargo metadata`.

python3 scripts/licenses.py             regrava licencas-terceiros.md
python3 scripts/licenses.py --confere   falha se o arquivo está velho, há licença fora do deny.toml ou faltam
                                        nos textos as licenças das fontes do egui
python3 scripts/licenses.py --textos A  junta em A os textos de licença, para acompanhar os binários
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
LIST_FILE = ROOT / "licencas-terceiros.md"

LICENSE_NAME = re.compile(r"(?i)^(licen[cs]e|copying|copyright|notice|unlicense|ofl|ufl|third.?party)|licen[cs]e.*\.txt$")
# Textos de licença cujo nome não diz que são.
OTHER_TEXTS = {"epaint_default_fonts": ["fonts/Hack-Regular.txt", "fonts/egui-icons.txt"]}

HEADER = """# Licenças de terceiros

Gerado por `python3 scripts/licenses.py` a partir do `cargo metadata`; não editar à mão. Inclui o que só é usado em teste e em outros sistemas.

## Fontes e ícones embutidos

| Item | Licença | Texto |
|---|---|---|
| Schibsted Grotesk | OFL-1.1 | `assets/fonts/OFL-schibsted-grotesk.txt` |
| Instrument Sans | OFL-1.1 | `assets/fonts/OFL-instrument-sans.txt` |
| JetBrains Mono | OFL-1.1 | `assets/fonts/OFL-jetbrains-mono.txt` |
| Phosphor Icons | MIT | `assets/icons/LICENSE-phosphor.txt` |

## Crates

| Crate | Versão | Licença |
|---|---|---|
"""


def allowed_licenses() -> set[str]:
    text = (ROOT / "deny.toml").read_text(encoding="utf-8")
    block = re.search(r"^allow = \[(.*?)^\]", text, re.M | re.S)
    if not block:
        sys.exit("licenses: deny.toml sem a lista `allow`")
    uncommented = re.sub(r"#.*", "", block.group(1))
    return set(re.findall(r'"([^"]+)"', uncommented))


def is_accepted(expression: str, allowed: set[str]) -> bool:
    """Diz se a expressão SPDX pode ser cumprida só com licenças da lista."""
    tokens = re.findall(r"\(|\)|[^\s()]+", expression.replace("/", " OR "))

    def any_of() -> bool:
        accepted = all_of()
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            accepted = all_of() or accepted
        return accepted

    def all_of() -> bool:
        accepted = term()
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            accepted = term() and accepted
        return accepted

    def term() -> bool:
        token = tokens.pop(0)
        if token == "(":
            accepted = any_of()
            tokens.pop(0)
            return accepted
        if tokens and tokens[0] == "WITH":
            token = f"{token} {tokens.pop(0)} {tokens.pop(0)}"
        return token in allowed

    return any_of()


def check_expressions() -> None:
    allowed = {"MIT", "Apache-2.0 WITH LLVM-exception"}
    assert is_accepted("MIT OR GPL-3.0", allowed)
    assert is_accepted("GPL-3.0/MIT", allowed)
    assert not is_accepted("MIT AND GPL-3.0", allowed)
    assert not is_accepted("(MIT OR Apache-2.0) AND OFL-1.1", allowed)
    assert is_accepted("Apache-2.0 WITH LLVM-exception", allowed)
    assert not is_accepted("Apache-2.0", allowed)


def check_font_texts(text: str) -> None:
    """As fontes de reserva do egui vão dentro da janela e têm as licenças numa subpasta da crate."""
    missing = [excerpt for excerpt in ("UBUNTU FONT LICENCE", "Bitstream Vera", "John Slegers") if excerpt not in text]
    if missing or re.search(r"^epaint_default_fonts ", text, re.M):
        sys.exit(f"licenses: textos sem as licenças das fontes do egui; faltam: {', '.join(missing)}")


def dependencies() -> list[dict]:
    output = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT, check=True, capture_output=True, encoding="utf-8",
    ).stdout
    metadata = json.loads(output)
    ours = set(metadata["workspace_members"])
    others = [package for package in metadata["packages"] if package["id"] not in ours]
    return sorted(others, key=lambda package: (package["name"], package["version"]))


def render(packages: list[dict]) -> str:
    rows = []
    for package in packages:
        # Sem `source` é crate em caminho local: a cópia alterada de third_party/.
        name = package["name"] if package["source"] else f"{package['name']} (cópia alterada, ver NOTICE)"
        rows.append(f"| {name} | {package['version']} | {package['license']} |")
    return HEADER + "\n".join(rows) + "\n"


def license_files(crate: str, directory: Path) -> list[Path]:
    """Procura na crate inteira: fontes e código C de terceiros trazem a licença em subpasta."""
    found = [file for file in directory.rglob("*")
             if file.is_file() and file.suffix != ".rs"
             and (LICENSE_NAME.search(file.name) or file.parent.name == "LICENSES")]
    return sorted(found + [directory / other for other in OTHER_TEXTS.get(crate, [])])


def license_texts(packages: list[dict]) -> str:
    users: dict[str, list[str]] = {}
    without_text = []
    for package in packages:
        directory = Path(package["manifest_path"]).parent
        files = license_files(package["name"], directory)
        name = f"{package['name']} {package['version']}"
        if not files:
            without_text.append(f"{name} ({package['license']})")
        for file in files:
            names = users.setdefault(file.read_text(encoding="utf-8", errors="replace").strip(), [])
            if name not in names:
                names.append(name)
    blocks = [f"Usado por: {', '.join(names)}\n\n{text}" for text, names in users.items()]
    blocks.append("Publicadas sem arquivo de licença:\n\n" + "\n".join(without_text))
    for file in sorted(ROOT.glob("assets/*/*.txt")):
        blocks.append(f"Usado por: {file.name}\n\n{file.read_text(encoding='utf-8').strip()}")
    return ("\n\n" + "=" * 100 + "\n\n").join(blocks) + "\n"


def main() -> None:
    options = sys.argv[1:]
    check_expressions()
    packages = dependencies()
    if options[:1] == ["--textos"] and len(options) == 2:
        Path(options[1]).write_text(license_texts(packages), encoding="utf-8")
        return
    allowed = allowed_licenses()
    rejected = [f"{package['name']} {package['version']}: {package['license']}" for package in packages
                if not package["license"] or not is_accepted(package["license"], allowed)]
    if rejected:
        sys.exit("licenses: fora da lista do deny.toml:\n" + "\n".join(rejected))
    check_font_texts(license_texts(packages))
    rendered = render(packages)
    if not options:
        LIST_FILE.write_bytes(rendered.encode("utf-8"))
    elif options != ["--confere"]:
        sys.exit(__doc__)
    elif not LIST_FILE.exists() or LIST_FILE.read_text(encoding="utf-8") != rendered:
        sys.exit("licenses: licencas-terceiros.md está velho; rode python3 scripts/licenses.py")
    print(f"licenses: {len(packages)} dependências, todas com licença permitida")


if __name__ == "__main__":
    main()
