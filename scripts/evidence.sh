#!/bin/sh
# Sobe o semeador de exemplo e opera a janela por roteiro, só em 127.0.0.1. Nada é capturado da tela do
# sistema, e a pasta da pessoa nos processos é temporária.
# Uso: scripts/evidence.sh          imagens da janela em docs/evidencias/design e a saída de
#                                   `seedpace --json download` em docs/evidencias/demo.jsonl
#      scripts/evidence.sh --video  o vídeo site/media/demo.mp4, com o binário --release e o ffmpeg
set -eu

cd "$(dirname "$0")/.."
root=$(pwd)
images="$root/docs/evidencias/design"
profile=debug
case "${1:-}" in
    "") cargo build --workspace --bins --examples --locked -j 4 ;;
    --video)
        command -v ffmpeg > /dev/null || { echo "evidências: o vídeo precisa do ffmpeg" >&2; exit 1; }
        profile=release
        cargo build --workspace --bins --examples --locked -j 4 --release
        ;;
    *) echo "uso: scripts/evidence.sh [--video]" >&2; exit 2 ;;
esac
binaries="$root/${CARGO_TARGET_DIR:-target}/$profile"

work_dir=$(mktemp -d /private/tmp/seedpace-XXXXXX)
seeder=""
target=""
cleanup() {
    for pid in $target $seeder; do kill "$pid" 2>/dev/null || true; done
    for pid in $target $seeder; do wait "$pid" 2>/dev/null || true; done
    rm -rf "$work_dir"
}
trap cleanup EXIT
trap 'exit 1' INT TERM

fail() {
    echo "evidências: $1" >&2
    exit 1
}

# Espera o processo em `target` por até $1 segundos e devolve o código de saída dele.
wait_target() {
    remaining=$(($1 * 10))
    while kill -0 "$target" 2>/dev/null; do
        remaining=$((remaining - 1))
        [ "$remaining" -gt 0 ] || fail "passou de $1 s: $(ps -p "$target" -o command=)"
        sleep 0.1
    done
    code=0
    wait "$target" || code=$?
    target=""
    return "$code"
}

# cli CASA argumentos...: o CLI com a pasta da pessoa e o estado dentro de CASA.
cli() {
    home=$1
    shift
    HOME="$home" "$binaries/seedpace" --state "$home/state" --local-only 4252 "$@" &
    target=$!
    wait_target 90
}

# Começa um download e o interrompe como um Ctrl+C: o que chegou fica para a janela continuar.
interrupted_cli() {
    home=$1
    seconds=$2
    shift 2
    HOME="$home" "$binaries/seedpace" --state "$home/state" --local-only 4252 "$@" > "$work_dir/cli.txt" &
    target=$!
    sleep "$seconds"
    kill -INT "$target" 2>/dev/null || true
    wait_target 20 || true
}

# window CASA ROTEIRO [torrents...]
window() {
    home=$1
    script=$2
    shift 2
    HOME="$home" "$binaries/seedpace-app" --state "$home/state" --local-only 4252 \
        --script "$script" "$@" &
    target=$!
    wait_target 90 || fail "a janela não terminou o roteiro"
}

# shots CENA tamanhos...: os passos que fotografam a cena nos dois temas.
shots() {
    scene=$1
    shift
    for theme in dark light; do
        for size in "$@"; do
            printf 'theme %s;size %s;wait 0.4;shot %s/window-%s-%s-%s.png;' \
                "$theme" "$size" "$images" "$scene" "$theme" "$size"
        done
    done
}

new_home() {
    mkdir -p "$work_dir/$1/Downloads"
    echo "$work_dir/$1"
}

for port in 4250 4251 4252; do
    ! lsof -nP -iTCP:"$port" -sTCP:LISTEN > /dev/null 2>&1 || fail "a porta $port está ocupada"
done

"$binaries/examples/demo" "$work_dir" > "$work_dir/demo.txt" &
seeder=$!
remaining=900
until [ -s "$work_dir/demo.txt" ]; do
    remaining=$((remaining - 1))
    [ "$remaining" -gt 0 ] || fail "o semeador não subiu"
    kill -0 "$seeder" 2>/dev/null || fail "o semeador morreu ao subir"
    sleep 0.1
done

if [ "$profile" = release ]; then
    home=$(new_home video)
    cli "$home" limit --down 2M > /dev/null
    # Uma vaga só, para a fila andar à vista. O CLI não muda esse ajuste.
    sed -i.bak -E 's/"max_downloading": *3/"max_downloading":1/' "$home/state/seedpace.json"
    grep -q '"max_downloading":1' "$home/state/seedpace.json" || fail "a fila não ficou com uma vaga"
    # Do "Adicionar", cinco Shift+Tab chegam em "mirante.raw".
    back="key shift+Tab;wait 0.3;key shift+Tab;wait 0.3;key shift+Tab;wait 0.3;key shift+Tab;wait 0.3;key shift+Tab;"
    video="size 1280x800;wait 3;${back}wait 0.8;key Space;wait 1.5;"
    video="${video}key Tab;key Tab;key Tab;key Tab;key Tab;wait 0.8;key Enter;"
    video="${video}wait 2.5;key Enter;wait 2.5;key Enter;wait 2;key ArrowDown;wait 1.5;key ArrowDown;wait 5;"
    # Pausa o segundo, o terceiro ocupa a vaga; ao retomar, o segundo volta a baixar.
    video="${video}key Space;wait 5;key Space;wait 4;key ArrowDown;wait 20;key Home;wait 2"
    window "$home" "$video" --record "$work_dir/frames" "$work_dir/fotos-da-serra.torrent" \
        "$work_dir/disco-ao-vivo-flac.torrent" "$work_dir/distribuicao-exemplo.iso.torrent"
    ffmpeg -v error -y -f concat -i "$work_dir/frames/frames.txt" \
        -vf "scale=1280:800:flags=lanczos,fps=30,format=yuv420p" -c:v libx264 -crf 23 -preset slow \
        -movflags +faststart -map_metadata -1 "$root/site/media/demo.mp4"
    echo "evidências: vídeo com $(grep -c '^file ' "$work_dir/frames/frames.txt") quadros em site/media/demo.mp4"
    exit 0
fi

mkdir -p "$images"
rm -f "$images"/window-*.png

# Lista vazia.
home=$(new_home empty)
window "$home" "wait 1;$(shots empty 960x600 1280x800 1600x1000)"

# Lista viva: um completo, dois baixando devagar, um parado e um magnet sem quem responda.
home=$(new_home list)
cli "$home" download "$work_dir/fotos-da-serra.torrent" --exit-when-done > /dev/null
cli "$home" limit --down 600K > /dev/null
printf 'anotações da horta, para semear\n' > "$home/Downloads/anotacoes-da-horta.txt"
cli "$home" create "$home/Downloads/anotacoes-da-horta.txt" -o "$work_dir/anotacoes.torrent" > /dev/null
interrupted_cli "$home" 3 download "$work_dir/disco-ao-vivo-flac.torrent" "$work_dir/distribuicao-exemplo.iso.torrent"
interrupted_cli "$home" 2 download "$work_dir/anotacoes.torrent" --stopped --use-existing
interrupted_cli "$home" 2 download \
    "magnet:?xt=urn:btih:9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5&dn=cartilha-de-horta&tr=http://127.0.0.1:4259/announce"
# Três setas: o terceiro da fila é a distribuição, que ainda está baixando.
list="wait 2;key ArrowDown;key ArrowDown;key ArrowDown;wait 1.5;"
list="$list$(shots list 960x600 1280x800 1440x900 1600x1000)size 1280x800;"
for theme in dark light; do
    list="${list}theme $theme;key cmd+Comma;wait 0.4;shot $images/window-settings-$theme-1280x800.png;key Escape;"
done
window "$home" "$list"

# Remover apagando: os três já estavam na pasta. Os dois escolhidos também saem, o outro fica.
home=$(new_home remove)
cp -R "$work_dir/origin/fotos-da-serra" "$home/Downloads/"
cli "$home" download "$work_dir/fotos-da-serra.torrent" --only 0,1 --use-existing --exit-when-done > /dev/null
# Do "Cancelar", Shift+Tab chega em "Apagar também os arquivos".
remove="wait 1.5;key ArrowDown;key Delete;wait 0.4;key shift+Tab;key Space;wait 0.6;"
window "$home" "$remove$(shots remove 960x600 1280x800 1440x900)"

# Adicionar: a prévia com a pasta final e os arquivos.
home=$(new_home add)
window "$home" "wait 1.5;$(shots add 960x600 1280x800 1600x1000)" "$work_dir/fotos-da-serra.torrent"

# Arquivos que já existem no destino: Enter adiciona e o aviso aparece.
home=$(new_home existing)
cp -R "$work_dir/origin/fotos-da-serra" "$home/Downloads/"
window "$home" "wait 1.5;key Enter;wait 1;$(shots add-existing 960x600)" "$work_dir/fotos-da-serra.torrent"

# Três de uma vez, e um arquivo que não é torrent.
home=$(new_home many)
window "$home" "wait 1.5;$(shots add-many 1280x800)" "$work_dir/fotos-da-serra.torrent" \
    "$work_dir/disco-ao-vivo-flac.torrent" "$work_dir/distribuicao-exemplo.iso.torrent"
home=$(new_home rejected)
printf 'isto não é um torrent' > "$work_dir/quebrado.torrent"
window "$home" "wait 1.5;$(shots add-rejected 960x600)" "$work_dir/quebrado.torrent"

# A gravação quadro a quadro.
home=$(new_home recording)
window "$home" "wait 4" --record "$work_dir/frames"
frames=$(grep -c '^file ' "$work_dir/frames/frames.txt")
[ "$frames" -ge 5 ] || fail "o filme saiu com só $frames quadros"

# Uma janela que não coube na tela sairia menor do que o nome do arquivo diz.
for image in "$images"/window-*.png; do
    size=${image##*-}
    size=${size%.png}
    file "$image" | grep -q "PNG image data, ${size%x*} x ${size#*x}," ||
        fail "$(basename "$image") não saiu com $size"
done

# A mesma coisa pela linha de comando, em JSON.
home=$(new_home json)
cli "$home" --json download "$work_dir/fotos-da-serra.torrent" --exit-when-done > "$work_dir/demo.jsonl"
sed "s|$home|~|g" "$work_dir/demo.jsonl" > "$root/docs/evidencias/demo.jsonl"
! grep -nE '/Users/|/home/|/private/' "$root/docs/evidencias/demo.jsonl" ||
    fail "demo.jsonl tem caminho desta máquina"

echo "evidências: $(find "$images" -name 'window-*.png' | wc -l | tr -d ' ') imagens da janela, $frames quadros de filme e demo.jsonl"
