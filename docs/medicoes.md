# Medições

> Números de 23/12/2026, com os nomes que o projeto tinha então nos resultados. Os comandos foram atualizados para os nomes de hoje. A carga foi medida de novo em 26/12/2026: ver [validacao.md](validacao.md).

T6, 23/12/2026. Máquina: Apple M2 (8 núcleos, 24 GB), macOS 27.2.1, rustc 1.97.1. Compilação de depuração, salvo onde está escrito `--release`. Outras equipes dividiam a máquina, então os tempos são indicação, não referência. Toda a rede foi em `127.0.0.1`.

## Memória contra tracker hostil (critério 14)

RSS do binário `seedpace`, lido com `ps -o rss= -p` antes do ataque e a cada 100 ms durante. O teto do teste é crescer menos de 64 MiB, e o torrent tem de concluir pelo tracker bom.

| Ataque | Antes | Pico | Duração |
| --- | --- | --- | --- |
| Resposta de 256 MiB, 1 MiB de listas e resposta sem fim | 22.672 KiB | 26.656 KiB | 35 s |
| 170 mil endereços inventados por resposta | 23.728 KiB | 35.216 KiB | 20 s |
| O mesmo, sem a cota de endereços (antes da correção) | 21.888 KiB | 2.837.008 KiB | 20 s |
| O primeiro, sem o teto de 1 MiB (removido de propósito) | 22.256 KiB | 553.136 KiB | 35 s |

Tracker que responde `interval 0`: 4.270 pedidos em 5 s antes da correção; depois, entre 2 e 8.

```
cargo test -p seedpace-cli --locked --test hostile -- --nocapture --test-threads=1
```

## Carga

| O quê | Resultado |
| --- | --- |
| 20 torrents de 606 kB, fila de 2 | nunca mais de 2 baixando; os 20 concluíram em 5,4 s |
| Limite de 1 MiB/s, média de 10 s | descida 1023,9 KiB/s, subida 1023,9 KiB/s (teto do critério: 1,2 MiB/s) |
| 20 pausas e retomadas durante o envio | enviado nunca diminuiu: 11.501.568 B contra 11.403.264 B recebidos pelo outro lado; ratio 0,18, igual depois de reabrir |
| 600 arquivos, processo começando com limite de 256 abertos | conclui (antes: "Too many open files") |

```
cargo test -p seedpace-engine --locked --test load -- --ignored --nocapture --test-threads=1
```

## Lista com 10.000 torrents

Em `--release`: 198 µs por quadro, 326 µs com tudo selecionado, 670 µs quando chega um retrato novo. O teto do critério 17 é 4 ms.

```
cargo test -p seedpace-ui --release --locked --test list ten_thousand -- --nocapture
```

## Suíte

`cargo test --workspace --locked`: 223 testes passaram e 3 ficaram ignorados (os de carga, 52 s). Levou 470 s de relógio, contando compilação e a fila da máquina; só os testes somam cerca de 7 minutos. A meta de 1 minuto não é cumprida: os testes com rede usam dez portas fixas e rodam um de cada vez, e vários esperam prazos reais (30 s do tracker, 10 s de medida).

## Windows

`cargo check --workspace --tests --locked --target x86_64-pc-windows-msvc` para em `aws-lc-sys`, que pede os cabeçalhos do MSVC. O mesmo comando só com `-p seedpace-core -p seedpace-ui` passava. A prova do Windows hoje é o CI, que compila e roda a suíte lá.

## Limites para o README

Já levados ao README em 24/12/2026. O registro do que se pediu:

**Trocar** o item "Muitos arquivos": o app agora pede ao sistema o limite máximo de arquivos abertos. Um torrent só falha com "Too many open files" se tiver mais arquivos do que esse máximo (testado: 600 arquivos partindo de 256; o máximo estourado não foi testado).

**Acrescentar:**

- **Arquivo mexido por fora.** Com o app fechado, arquivo apagado ou encurtado é percebido ao abrir. Conteúdo trocado sem mudar o tamanho não é: o torrent continua "concluído" até "Verificar de novo".
- **Estado estragado.** Se o mapa de pedaços guardado estragar, o app pode mostrar o torrent errado (concluído sem estar, ou o contrário) até "Verificar de novo". Se a lista, a reserva dela e o `session.json` estragarem juntos, o app abre vazio; os arquivos baixados ficam, e é preciso adicionar os `.torrent` de novo.
- **Endereços de pares.** Cada tracker entrega no máximo 1.000 endereços novos a cada 10 minutos.
- **Memória.** Esse teto vale por tracker: um `.torrent` com muitos trackers hostis soma. Pares vindos de outros pares (PEX) e da DHT não passam por ele, e o motor guarda todos. Nenhum dos dois casos foi medido.
