# Linha de comando

`correnteza` usa o mesmo motor da janela e a mesma pasta de estado. Só um dos dois fica aberto por vez nessa pasta.

```sh
cargo build --release --locked -p correnteza-cli   # gera target/release/correnteza
```

## Comandos

| Comando | O que faz |
|---|---|
| `correnteza arquivos <fonte>` | mostra o nome, o tamanho e o índice de cada arquivo de um `.torrent` ou magnet |
| `correnteza baixar <fonte>...` | adiciona e roda, mostrando o progresso |
| `correnteza rodar` | baixa e semeia o que está na lista, até Ctrl-C |
| `correnteza lista` | mostra a lista como foi gravada pela última vez |
| `correnteza pausar <id>` | pausa |
| `correnteza retomar <id>` | retoma, ou tenta de novo o que está com erro |
| `correnteza verificar <id>` | confere cada pedaço no disco e espera terminar |
| `correnteza remover <id> [--apagar-arquivos]` | tira da lista e, se pedido, apaga os arquivos do torrent, inclusive os escolhidos que já estavam na pasta |
| `correnteza fila <id> <posição>` | muda o lugar na fila; 1 é o topo |
| `correnteza limite [--descida N] [--subida N]` | mostra ou muda os limites globais; `500K`, `2M`; 0 tira o limite; o menor é 16 KiB/s |
| `correnteza criar <caminho> --tracker URL -o arquivo.torrent` | cria um `.torrent` |

`<id>` é o começo do info hash, como aparece na primeira coluna. Precisa ser de um torrent só.

`<fonte>` é o caminho de um `.torrent` ou um magnet entre aspas.

## Opções de `baixar`

| Opção | Efeito |
|---|---|
| `--pasta P` | onde salvar; sem ela, a pasta de downloads |
| `--so 0,2` | só esses arquivos, pelos índices de `arquivos`; vale para uma fonte só |
| `--parado` | adiciona sem baixar e sai |
| `--usar-existentes` | usa os arquivos que já estão no destino, depois de conferir |
| `--sair-ao-concluir` | sai quando tudo concluir, sem semear |
| `--ate-ratio 1.5` | semeia até enviar 1,5 vez o tamanho, pausa e sai; vale só para este comando e não muda os ajustes |

Sem `--sair-ao-concluir`, `--parado` ou `--ate-ratio`, o comando continua semeando até Ctrl-C.

Magnet é guardado na hora, com a pasta e os arquivos pedidos. Se o processo morrer antes de os metadados chegarem, `rodar` continua o pedido.

## Opções de todos os comandos

| Opção | Efeito |
|---|---|
| `--estado PASTA` | onde fica a lista de torrents |
| `--so-local PORTA` | usa só 127.0.0.1, sem DHT, LSD nem UPnP; para teste e demonstração. Ver abaixo |
| `--json` | um objeto JSON por linha |

Com `--so-local`, só é chamado o tracker que tem um endereço `127.x.x.x` escrito na URL. Os outros continuam no torrent e são ignorados nessa abertura, inclusive `[::1]` e nomes como `localhost`, porque perguntar por um nome já pode sair do computador. Pares de fora também são descartados, venham do tracker ou de outro par. Sem `--so-local`, tudo volta a valer.

Com `--json`, `baixar` e `rodar` escrevem um retrato a cada mudança (`serie`, `torrents`, `descida`, `subida`, `config`), e cada item de `torrents` traz o resumo inteiro. Os outros comandos que mudam a lista escrevem um retrato no fim. `lista` escreve o último gravado, ou nada se nunca houve um. `arquivos` escreve a prévia. `criar` escreve só o caminho, com ou sem `--json`.

`lista` não abre o motor e funciona com o Correnteza aberto. A lista e os estados são gravados quando mudam; o progresso, a cada 30 segundos e ao fechar.

`lista` e `arquivos` de um `.torrent` não criam nada. `arquivos` de um magnet precisa abrir o motor para buscar os metadados, e tira o magnet da lista quando termina.

## Códigos de saída

| Código | Quando |
|---|---|
| 0 | deu certo, ou Ctrl-C |
| 1 | erro: `<id>` que não existe, destino ocupado sem `--usar-existentes`, arquivo que não pôde ser apagado (o erro lista quais), torrent com erro |
| 2 | uso errado |
| 3 | a pasta de estado está em uso por outro Correnteza |

`kill -9` ou falta de energia não estragam arquivo: a próxima abertura confere tudo antes de continuar. `kill` sem `-9` conta como queda também; para fechar direito, use Ctrl-C.
