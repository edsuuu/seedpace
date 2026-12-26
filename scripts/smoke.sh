#!/bin/sh
# Semeia um torrent local, baixa pelo CLI, abre a janela com a mesma lista e confere que ela desenha e se fotografa.
# Uso: compilar com `cargo build --workspace --examples --bins --locked` e rodar scripts/smoke.sh [imagem.png]
set -eu

cd "$(dirname "$0")/.."
binaries="${CARGO_TARGET_DIR:-target}/debug"
for binary in seedpace seedpace-app examples/demo; do
    [ -x "$binaries/$binary" ] || { echo "falta $binaries/$binary: compile antes" >&2; exit 1; }
done

work_dir=$(mktemp -d /private/tmp/seedpace-XXXXXX)
seeder=""
target=""
cleanup() {
    for pid in $seeder $target; do kill "$pid" 2>/dev/null || true; done
    for pid in $seeder $target; do wait "$pid" 2>/dev/null || true; done
    rm -rf "$work_dir"
}
trap cleanup EXIT
trap 'exit 1' INT TERM

# Roda o comando e o encerra se passar de 60 s.
with_deadline() {
    "$@" &
    target=$!
    remaining=600
    while kill -0 "$target" 2>/dev/null; do
        remaining=$((remaining - 1))
        [ "$remaining" -gt 0 ] || { echo "passou de 60 s: $1" >&2; exit 1; }
        sleep 0.1
    done
    code=0
    wait "$target" || code=$?
    target=""
    return "$code"
}

"$binaries/examples/demo" "$work_dir" > "$work_dir/demo.txt" &
seeder=$!
remaining=600
until [ -s "$work_dir/demo.txt" ]; do
    remaining=$((remaining - 1))
    [ "$remaining" -gt 0 ] || { echo "o semeador não subiu" >&2; exit 1; }
    sleep 0.1
done

mkdir "$work_dir/downloads"
with_deadline "$binaries/seedpace" --state "$work_dir/state" --local-only 4252 \
    download "$work_dir/fotos-da-serra.torrent" --dir "$work_dir/downloads" --exit-when-done
diff -r "$work_dir/origin/fotos-da-serra" "$work_dir/downloads/fotos-da-serra"

image="${1:-$work_dir/window.png}"
with_deadline "$binaries/seedpace-app" --state "$work_dir/state" --local-only 4252 --smoke --print "$image"
[ -s "$image" ] || { echo "a imagem da janela saiu vazia" >&2; exit 1; }
echo "fumaça: baixou, abriu a janela, desenhou 60 quadros e gravou $(wc -c < "$image" | tr -d ' ') bytes de imagem"
