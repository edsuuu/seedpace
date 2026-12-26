# Linha de comando

`seedpace` usa o mesmo motor da janela e a mesma pasta de estado. Só um dos dois fica aberto por vez nessa pasta.

A janela, `seedpace-app`, aceita `--state` e `--local-only`, com o mesmo efeito, e `.torrent` ou magnets como argumento. As outras opções dela (`--smoke`, `--print`, `--script` e `--record`) servem para prova: ver `seedpace-app --help`.

```sh
cargo build --release --locked -p seedpace-cli   # gera target/release/seedpace
```

Comandos, opções e as chaves do JSON são em inglês. Ajuda, mensagens e a saída em texto são em português.

## Comandos

| Comando | O que faz |
|---|---|
| `seedpace files <fonte>` | mostra o nome, o tamanho e o índice de cada arquivo de um `.torrent` ou magnet |
| `seedpace download <fonte>...` | adiciona e roda, mostrando o progresso |
| `seedpace run` | baixa e semeia o que está na lista, até Ctrl-C |
| `seedpace list` | mostra a lista como foi gravada pela última vez |
| `seedpace pause <id>` | pausa |
| `seedpace resume <id>` | retoma, ou tenta de novo o que está com erro |
| `seedpace verify <id>` | confere cada pedaço no disco e espera terminar |
| `seedpace remove <id> [--delete-files]` | tira da lista e, se pedido, apaga os arquivos do torrent, inclusive os escolhidos que já estavam na pasta |
| `seedpace queue <id> <posição>` | muda o lugar na fila; 1 é o topo |
| `seedpace limit [--down N] [--up N]` | mostra ou muda os limites globais; `500K`, `2M`; 0 tira o limite; o menor é 16 KiB/s |
| `seedpace create <caminho> --tracker URL -o arquivo.torrent` | cria um `.torrent` |

`<id>` é o começo do info hash, como aparece na primeira coluna. Precisa ser de um torrent só.

`<fonte>` é o caminho de um `.torrent` ou um magnet entre aspas.

## Opções de `download`

| Opção | Efeito |
|---|---|
| `--dir P` | onde salvar; sem ela, a pasta de downloads |
| `--only 0,2` | só esses arquivos, pelos índices de `files`; vale para uma fonte só |
| `--stopped` | adiciona sem baixar e sai |
| `--use-existing` | usa os arquivos que já estão no destino, depois de conferir |
| `--exit-when-done` | sai quando tudo concluir, sem semear |
| `--until-ratio 1.5` | semeia até enviar 1,5 vez o tamanho, pausa e sai; vale só para este comando e não muda os ajustes |

Sem `--exit-when-done`, `--stopped` ou `--until-ratio`, o comando continua semeando até Ctrl-C.

Magnet é guardado na hora, com a pasta e os arquivos pedidos. Se o processo morrer antes de os metadados chegarem, `run` continua o pedido.

## Opções de todos os comandos

| Opção | Efeito |
|---|---|
| `--state DIR` | onde fica a lista de torrents |
| `--local-only PORT` | usa só 127.0.0.1, sem DHT, LSD nem UPnP; para teste e demonstração. Ver abaixo |
| `--json` | um objeto JSON por linha. Ver [Saída em JSON](#saída-em-json) |

Com `--local-only`, só é chamado o tracker que tem um endereço `127.x.x.x` escrito na URL. Os outros continuam no torrent e são ignorados nessa abertura, inclusive `[::1]` e nomes como `localhost`, porque perguntar por um nome já pode sair do computador. Pares de fora também são descartados, venham do tracker ou de outro par. Sem `--local-only`, tudo volta a valer.

`list` não abre o motor e funciona com o Seedpace aberto. A lista e os estados são gravados quando mudam; o progresso, a cada 30 segundos e ao fechar.

`list` e `files` de um `.torrent` não criam nada. `files` de um magnet precisa abrir o motor para buscar os metadados, e tira o magnet da lista quando termina.

A variável `SEEDPACE_LOG` liga o log na saída de erro, como `SEEDPACE_LOG=info`. Sem ela, nada é escrito. O log pode trazer a URL do tracker, que às vezes tem chave pessoal.

## Saída em JSON

Com `--json`, `download` e `run` escrevem um retrato a cada mudança. Os outros comandos que mudam a lista escrevem um retrato no fim. `list` escreve o último gravado, ou nada se nunca houve um. `files` escreve a prévia. `create` escreve só o caminho, com ou sem `--json`.

O retrato:

| Chave | Conteúdo |
|---|---|
| `serial` | cresce a cada mudança publicada |
| `torrents` | a lista, na ordem da fila |
| `down_rate`, `up_rate` | bytes por segundo, somando todos |
| `config` | os ajustes: `default_dir`, `max_downloading`, `down_limit`, `up_limit`, `ratio_target`, `network` (`listen`, `port`, `dht`, `lsd`, `upnp`), `theme` (`dark` ou `light`) e `reduce_motion` |

Cada item de `torrents`:

| Chave | Conteúdo |
|---|---|
| `id`, `name` | info hash e nome |
| `dir` | destino final, já com a subpasta do torrent |
| `state` | `fetching_metadata`, `verifying`, `downloading`, `seeding`, `queued`, `stopped`, `completed` ou `failed` |
| `error` | o motivo, quando `state` é `failed` |
| `awaiting_choice` | magnet com metadados e ainda sem pasta nem arquivos escolhidos |
| `size`, `downloaded` | bytes, só dos arquivos escolhidos |
| `uploaded` | bytes enviados ao todo; não zera ao pausar nem ao reabrir |
| `down_rate`, `up_rate` | bytes por segundo |
| `eta` | tempo que falta, em `secs` e `nanos`, ou `null` |
| `peers`, `position` | pares conectados e lugar na fila, a partir de 0 |
| `piece_bar` | mapa de pedaços em 48 células, de 0 a 255; vazio enquanto não há mapa |
| `added_at`, `completed_at` | segundos Unix |

A prévia tem `id`, `name`, `total`, `root` (a subpasta, ou `null` num arquivo solto) e `files`, com `index`, `path` e `size` de cada um. Um torrent pode pular índices: arquivo de preenchimento não aparece.

## Códigos de saída

| Código | Quando |
|---|---|
| 0 | deu certo, ou Ctrl-C |
| 1 | erro: `<id>` que não existe, destino ocupado sem `--use-existing`, arquivo que não pôde ser apagado (o erro lista quais), torrent com erro |
| 2 | uso errado |
| 3 | a pasta de estado está em uso por outro Seedpace |

`kill -9` ou falta de energia não estragam arquivo: a próxima abertura confere tudo antes de continuar. `kill` sem `-9` conta como queda também; para fechar direito, use Ctrl-C.
