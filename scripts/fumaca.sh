#!/bin/sh
# Semeia um torrent local, baixa pelo CLI, abre a janela com a mesma lista e confere que ela desenha e se fotografa.
# Uso: compilar com `cargo build --workspace --examples --bins --locked` e rodar scripts/fumaca.sh [imagem.png]
set -eu

cd "$(dirname "$0")/.."
binarios="${CARGO_TARGET_DIR:-target}/debug"
for binario in seedpace seedpace-app examples/demo; do
    [ -x "$binarios/$binario" ] || { echo "falta $binarios/$binario: compile antes" >&2; exit 1; }
done

pasta=$(mktemp -d /private/tmp/seedpace-XXXXXX)
semeador=""
alvo=""
limpar() {
    for pid in $semeador $alvo; do kill "$pid" 2>/dev/null || true; done
    for pid in $semeador $alvo; do wait "$pid" 2>/dev/null || true; done
    rm -rf "$pasta"
}
trap limpar EXIT
trap 'exit 1' INT TERM

# Roda o comando e o encerra se passar de 60 s.
com_prazo() {
    "$@" &
    alvo=$!
    restam=600
    while kill -0 "$alvo" 2>/dev/null; do
        restam=$((restam - 1))
        [ "$restam" -gt 0 ] || { echo "passou de 60 s: $1" >&2; exit 1; }
        sleep 0.1
    done
    codigo=0
    wait "$alvo" || codigo=$?
    alvo=""
    return "$codigo"
}

"$binarios/examples/demo" "$pasta" > "$pasta/demo.txt" &
semeador=$!
espera=600
until [ -s "$pasta/demo.txt" ]; do
    espera=$((espera - 1))
    [ "$espera" -gt 0 ] || { echo "o semeador não subiu" >&2; exit 1; }
    sleep 0.1
done

mkdir "$pasta/destino"
com_prazo "$binarios/seedpace" --state "$pasta/estado" --local-only 4252 \
    download "$pasta/fotos-da-serra.torrent" --dir "$pasta/destino" --exit-when-done
diff -r "$pasta/origem/fotos-da-serra" "$pasta/destino/fotos-da-serra"

imagem="${1:-$pasta/janela.png}"
com_prazo "$binarios/seedpace-app" --state "$pasta/estado" --local-only 4252 --fumaca --print "$imagem"
[ -s "$imagem" ] || { echo "a imagem da janela saiu vazia" >&2; exit 1; }
echo "fumaça: baixou, abriu a janela, desenhou 60 quadros e gravou $(wc -c < "$imagem" | tr -d ' ') bytes de imagem"
