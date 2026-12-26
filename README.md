# Seedpace

Cliente de torrent para desktop, todo em Rust. Cada torrent mostra o que está fazendo e quais pedaços já chegaram. O mesmo motor roda na janela e no terminal.

[English](README.en.md)

![Janela do Seedpace com cinco torrents em estados diferentes e o mapa de pedaços do selecionado](docs/evidencias/design/window-list-dark-1440x900.png)

## O que faz

- Abre `.torrent` (diálogo, arrastar para a janela ou argumento) e magnet.
- Mostra, antes de começar, os arquivos, o tamanho e a pasta final; você escolhe o que baixar.
- Fila, limites globais de velocidade e meta de ratio.
- Retoma de onde parou. Se o processo morrer, confere os arquivos antes de continuar.
- Ao adicionar um torrent, não sobrescreve arquivo que já existe sem você confirmar, e não corta arquivo maior que o do torrent.

## Compilar

Precisa do [Rust](https://rustup.rs) 1.97.1 ou mais novo.

```sh
git clone https://github.com/edsuuu/seedpace
cd seedpace
cargo build --release --locked
```

Saem dois programas em `target/release`: `seedpace-app` (janela) e `seedpace` (linha de comando).

## Experimentar sem sair do computador

O exemplo abre um tracker e um semeador em `127.0.0.1`, nas portas 4250 e 4251, com arquivos gerados na hora. Com `--local-only`, o Seedpace não usa DHT, descoberta local nem UPnP, não chama tracker de outro endereço e recusa pares de fora: nada vai para a internet.

Em um terminal, deixe o semeador rodando:

```sh
cargo run --release --locked -p seedpace-engine --example demo
```

Ele imprime o caminho do `.torrent` e o magnet de cada um dos três exemplos. Em outro terminal, na mesma pasta, pela linha de comando:

```sh
mkdir -p target/demo/baixado
./target/release/seedpace --state target/demo/cli --local-only 4252 \
    download target/demo/fotos-da-serra.torrent --dir target/demo/baixado --exit-when-done
```

Para o magnet, troque o caminho do `.torrent` pelo magnet impresso, entre aspas.

Pela janela:

```sh
./target/release/seedpace-app --state target/demo/janela --local-only 4252 \
    target/demo/distribuicao-exemplo.iso.torrent
```

O diálogo de adicionar abre com a pasta de downloads; confira e aperte Enter. Ctrl-C no primeiro terminal encerra o semeador.

## Atalhos

No macOS use Cmd; no Windows e no Linux, Ctrl.

| Tecla | O que faz |
|---|---|
| Cmd/Ctrl+O | abrir `.torrent` |
| Cmd/Ctrl+V | colar magnet |
| Cmd/Ctrl+F | filtrar por nome |
| Cmd/Ctrl+, | ajustes |
| Cmd/Ctrl+A | selecionar tudo |
| Setas, PageUp, PageDown, Home, End | andar na lista; com Shift, selecionar vários |
| Espaço | pausar ou retomar |
| Delete ou Backspace | remover (pede confirmação) |
| Tab e Shift+Tab | ir de um controle a outro; nas listas compridas dos diálogos, setas, PageUp, PageDown, Home e End rolam |
| Esc | fechar o diálogo; no filtro, voltar à lista |

## Linha de comando

```sh
./target/release/seedpace download arquivo.torrent
./target/release/seedpace list
./target/release/seedpace limit --down 2M
```

Todos os comandos, opções e códigos de saída estão em [docs/cli.md](docs/cli.md).

## Limites conhecidos

- **Sistemas.** O desenvolvimento é no macOS em Apple Silicon, onde a suíte roda e a janela é aberta. No Windows e no Linux, o CI compila e passa nos testes ([execução 51894667447](https://github.com/edsuuu/seedpace/actions/runs/51894667447)), mas ninguém abriu a janela. No Windows rodam menos testes: os de link simbólico, permissão e limite de arquivos abertos só existem em Unix.
- **Rede pública.** Todos os testes usam `127.0.0.1`. Nenhum download por DHT ou tracker público foi feito.
- **Protocolo.** Sem criptografia de protocolo (MSE), sem torrents só v2, sem limite de velocidade por torrent, sem `.torrent` por URL.
- **Depois de queda**, inclusive `kill` no processo, todos os torrents são conferidos por inteiro. Em torrents grandes leva minutos.
- **Fila.** Torrent sem pares segura a vaga até você mover ou pausar.
- **Muitos arquivos.** Cada arquivo de cada torrent fica aberto. O app pede ao sistema o limite máximo de arquivos abertos, então um torrent só falha com "Too many open files" se tiver mais arquivos do que esse máximo (testado com 600 arquivos partindo de um limite de 256; o máximo estourado não foi testado).
- **Arquivo mexido por fora.** Com o app fechado, arquivo apagado ou encurtado é percebido ao abrir. Conteúdo trocado sem mudar o tamanho não é: o torrent continua "concluído" até "Verificar de novo". Nos dois casos o arquivo editado conta como pedaço ruim e é baixado por cima, sem perguntar: para editar, copie o arquivo ou tire o torrent da lista antes.
- **Estado estragado.** Se o mapa de pedaços guardado estragar, o app pode mostrar o torrent errado (concluído sem estar, ou o contrário) até "Verificar de novo". Se a lista, a reserva dela e o `session.json` estragarem juntos, o app abre vazio; os arquivos baixados ficam, e é preciso adicionar os `.torrent` de novo.
- **Endereços de pares.** Cada tracker entrega no máximo 1.000 endereços novos a cada 10 minutos.
- **Lista do Correnteza.** O estado gravado quando o projeto se chamava Correnteza não é lido, e a pasta de estado padrão mudou de nome. Os arquivos antigos ficam como estavam. Com `--state` apontando para a pasta antiga, os torrents voltam parados, conferidos por inteiro; ajustes, ordem da fila, total enviado e magnets que ainda esperavam os metadados não voltam.
- **Memória.** Esse teto vale por tracker: um `.torrent` com muitos trackers hostis soma. Pares vindos de outros pares (PEX) e da DHT não passam por ele, e o motor guarda todos. Nenhum dos dois casos foi medido.
- **Pasta de destino.** Na linha de comando, `--dir` precisa apontar para uma pasta que já existe.
- **Remover apagando** também apaga os arquivos escolhidos que já estavam na pasta. A janela lista quais antes; a linha de comando não pergunta.
- **Texto.** Nomes em chinês, japonês e coreano aparecem como quadrados.
- **Testado só por dentro.** Os diálogos do sistema, arrastar arquivos para a janela e colar da área de transferência real não foram testados à mão.
- **Leitor de tela.** A árvore de acessibilidade é testada, mas o VoiceOver e outros leitores não foram ouvidos.
- **Distribuição.** Não há instalador nem binário assinado.
- **Alerta conhecido numa dependência.** RUSTSEC-2026-0293, na `ringbuf` 0.4.8, que vem com a `librqbit`. A versão corrigida não serve na `librqbit` 9.1.0, e o aviso está ignorado em [deny.toml](deny.toml). Ela só é usada no código de uTP, que o Seedpace não liga ([motivo](docs/decisoes.md)).
- **Dependência alterada.** O teto na resposta do tracker e parte do `--local-only` vêm de uma cópia local de `librqbit-tracker-comms`, ainda não enviada ao projeto original ([detalhes](third_party/librqbit-tracker-comms/ALTERACOES.md)).

## Desenvolver

```sh
cargo fmt --check
cargo clippy --workspace --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/licenses.py --confere
```

Os testes com rede usam as portas 4250 a 4259 de `127.0.0.1`, um de cada vez. Veja [como contribuir](CONTRIBUTING.md), as [primeiras tarefas](docs/primeiras-tarefas.md) e a [arquitetura](docs/arquitetura.md).

## Licença

[Apache-2.0](LICENSE). Atribuições em [NOTICE](NOTICE) e a lista de dependências em [licencas-terceiros.md](licencas-terceiros.md).
