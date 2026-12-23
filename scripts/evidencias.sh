#!/bin/sh
# Sobe o semeador de exemplo, opera a janela por roteiro só em 127.0.0.1, grava as imagens da própria
# janela em docs/evidencias/design e a saída de `correnteza --json baixar` em docs/evidencias/demo.jsonl.
# Uso: scripts/evidencias.sh (no Mac compartilhado, dentro de `vez tela 1`).
# A pessoa não aparece: a pasta dela nos processos é temporária, e nada é capturado da tela do sistema.
set -eu

cd "$(dirname "$0")/.."
raiz=$(pwd)
binarios="$raiz/${CARGO_TARGET_DIR:-target}/debug"
imagens="$raiz/docs/evidencias/design"

set -- cargo build --workspace --bins --examples --locked
[ -f ../programa/bin/vez ] && set -- python3 ../programa/bin/vez pesado 3 "$@"
CARGO_BUILD_JOBS=2 "$@"

pasta=$(mktemp -d /private/tmp/correnteza-XXXXXX)
semeador=""
alvo=""
limpar() {
    for pid in $alvo $semeador; do kill "$pid" 2>/dev/null || true; done
    for pid in $alvo $semeador; do wait "$pid" 2>/dev/null || true; done
    rm -rf "$pasta"
}
trap limpar EXIT
trap 'exit 1' INT TERM

falhar() {
    echo "evidências: $1" >&2
    exit 1
}

# Espera o processo em `alvo` por até $1 segundos e devolve o código de saída dele.
esperar() {
    restam=$(($1 * 10))
    while kill -0 "$alvo" 2>/dev/null; do
        restam=$((restam - 1))
        [ "$restam" -gt 0 ] || falhar "passou de $1 s: $(ps -p "$alvo" -o command=)"
        sleep 0.1
    done
    codigo=0
    wait "$alvo" || codigo=$?
    alvo=""
    return "$codigo"
}

# cli CASA argumentos...: o CLI com a pasta da pessoa e o estado dentro de CASA.
cli() {
    casa=$1
    shift
    HOME="$casa" "$binarios/correnteza" --estado "$casa/estado" --so-local 4252 "$@" &
    alvo=$!
    esperar 90
}

# Começa um download e o interrompe como um Ctrl+C: o que chegou fica para a janela continuar.
cli_interrompido() {
    casa=$1
    segundos=$2
    shift 2
    HOME="$casa" "$binarios/correnteza" --estado "$casa/estado" --so-local 4252 "$@" > "$pasta/cli.txt" &
    alvo=$!
    sleep "$segundos"
    kill -INT "$alvo" 2>/dev/null || true
    esperar 20 || true
}

# janela CASA ROTEIRO [torrents...]
janela() {
    casa=$1
    roteiro=$2
    shift 2
    HOME="$casa" "$binarios/correnteza-app" --estado "$casa/estado" --so-local 4252 \
        --roteiro "$roteiro" "$@" &
    alvo=$!
    esperar 90 || falhar "a janela não terminou o roteiro"
}

# fotos CENA tamanhos...: os passos que fotografam a cena nos dois temas.
fotos() {
    cena=$1
    shift
    for tema in escuro claro; do
        for tamanho in "$@"; do
            printf 'tema %s;tamanho %s;espera 0.4;foto %s/janela-%s-%s-%s.png;' \
                "$tema" "$tamanho" "$imagens" "$cena" "$tema" "$tamanho"
        done
    done
}

nova_casa() {
    mkdir -p "$pasta/$1/Downloads"
    echo "$pasta/$1"
}

for porta in 4250 4251 4252; do
    ! lsof -nP -iTCP:"$porta" -sTCP:LISTEN > /dev/null 2>&1 || falhar "a porta $porta está ocupada"
done

"$binarios/examples/demo" "$pasta" > "$pasta/demo.txt" &
semeador=$!
espera=900
until [ -s "$pasta/demo.txt" ]; do
    espera=$((espera - 1))
    [ "$espera" -gt 0 ] || falhar "o semeador não subiu"
    kill -0 "$semeador" 2>/dev/null || falhar "o semeador morreu ao subir"
    sleep 0.1
done

mkdir -p "$imagens"
rm -f "$imagens"/janela-*.png

# Lista vazia.
casa=$(nova_casa vazia)
janela "$casa" "espera 1;$(fotos vazia 960x600 1280x800 1600x1000)"

# Lista viva: um completo, dois baixando devagar, um parado e um magnet sem quem responda.
casa=$(nova_casa lista)
cli "$casa" baixar "$pasta/fotos-da-serra.torrent" --sair-ao-concluir > /dev/null
cli "$casa" limite --descida 600K > /dev/null
printf 'anotações da horta, para semear\n' > "$casa/Downloads/anotacoes-da-horta.txt"
cli "$casa" criar "$casa/Downloads/anotacoes-da-horta.txt" -o "$pasta/anotacoes.torrent" > /dev/null
cli_interrompido "$casa" 3 baixar "$pasta/disco-ao-vivo-flac.torrent" "$pasta/distribuicao-exemplo.iso.torrent"
cli_interrompido "$casa" 2 baixar "$pasta/anotacoes.torrent" --parado --usar-existentes
cli_interrompido "$casa" 2 baixar \
    "magnet:?xt=urn:btih:9f2c4be01d7a5583e6b0a9c1f4d27e8830b1c6a5&dn=cartilha-de-horta&tr=http://127.0.0.1:4259/announce"
# Três setas: o terceiro da fila é a distribuição, que ainda está baixando.
lista="espera 2;tecla ArrowDown;tecla ArrowDown;tecla ArrowDown;espera 1.5;"
lista="$lista$(fotos lista 960x600 1280x800 1440x900 1600x1000)tamanho 1280x800;"
for tema in escuro claro; do
    lista="${lista}tema $tema;tecla cmd+Comma;espera 0.4;foto $imagens/janela-ajustes-$tema-1280x800.png;tecla Escape;"
done
janela "$casa" "$lista"

# Remover apagando: dos três que já estavam na pasta, só um é escolhido, e a lista diz os dois que ficam.
casa=$(nova_casa remover)
cp -R "$pasta/origem/fotos-da-serra" "$casa/Downloads/"
cli "$casa" baixar "$pasta/fotos-da-serra.torrent" --so 0 --usar-existentes --sair-ao-concluir > /dev/null
# Do "Cancelar", Shift+Tab duas vezes chega em "Apagar também os arquivos".
remover="espera 1.5;"
for tema in escuro claro; do
    remover="${remover}tema $tema;tecla ArrowDown;tecla Delete;espera 0.4;tecla shift+Tab;tecla shift+Tab;tecla Space;espera 0.6;"
    remover="${remover}foto $imagens/janela-remover-$tema-1280x800.png;tecla Escape;espera 0.3;"
done
janela "$casa" "$remover"

# Adicionar: a prévia com a pasta final e os arquivos.
casa=$(nova_casa adicionar)
janela "$casa" "espera 1.5;$(fotos adicionar 960x600 1280x800 1600x1000)" "$pasta/fotos-da-serra.torrent"

# Arquivos que já existem no destino: Enter adiciona e o aviso aparece.
casa=$(nova_casa existentes)
cp -R "$pasta/origem/fotos-da-serra" "$casa/Downloads/"
janela "$casa" "espera 1.5;tecla Enter;espera 1;$(fotos existentes 960x600)" "$pasta/fotos-da-serra.torrent"

# Três de uma vez, e um arquivo que não é torrent.
casa=$(nova_casa varios)
janela "$casa" "espera 1.5;$(fotos varios 1280x800)" "$pasta/fotos-da-serra.torrent" \
    "$pasta/disco-ao-vivo-flac.torrent" "$pasta/distribuicao-exemplo.iso.torrent"
casa=$(nova_casa recusado)
printf 'isto não é um torrent' > "$pasta/quebrado.torrent"
janela "$casa" "espera 1.5;$(fotos recusado 960x600)" "$pasta/quebrado.torrent"

# A gravação quadro a quadro.
casa=$(nova_casa filme)
janela "$casa" "espera 2" --filme "$pasta/quadros"
quadros=$(grep -c '^file ' "$pasta/quadros/quadros.txt")
[ "$quadros" -ge 5 ] || falhar "o filme saiu com só $quadros quadros"

# Uma janela que não coube na tela sairia menor do que o nome do arquivo diz.
for imagem in "$imagens"/janela-*.png; do
    tamanho=${imagem##*-}
    tamanho=${tamanho%.png}
    file "$imagem" | grep -q "PNG image data, ${tamanho%x*} x ${tamanho#*x}," ||
        falhar "$(basename "$imagem") não saiu com $tamanho"
done

# A mesma coisa pela linha de comando, em JSON.
casa=$(nova_casa json)
cli "$casa" --json baixar "$pasta/fotos-da-serra.torrent" --sair-ao-concluir > "$pasta/demo.jsonl"
sed "s|$casa|~|g" "$pasta/demo.jsonl" > "$raiz/docs/evidencias/demo.jsonl"
! grep -nE '/Users/|/home/|/private/' "$raiz/docs/evidencias/demo.jsonl" ||
    falhar "demo.jsonl tem caminho desta máquina"

echo "evidências: $(find "$imagens" -name 'janela-*.png' | wc -l | tr -d ' ') imagens da janela, $quadros quadros de filme e demo.jsonl"
