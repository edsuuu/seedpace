# Decisões

Registro curto do que foi decidido sem perguntar. O motivo completo de cada escolha de arquitetura está em `docs/arquitetura.md`.

## 23/12/2026, planejamento

- **Motor:** `librqbit` 9.1.0, medida em protótipo (`docs/prototipos/`). Motor próprio descartado: a biblioteca cobre o que a v1 precisa.
- **Interface:** `egui`/`eframe` 0.38.1, medida em protótipo. Mesma biblioteca do `puxa`, que chegou à mesma escolha por conta própria. Webview não foi necessário.
- **Identidade separada do `puxa`:** mesma biblioteca, mesmos ícones (Phosphor) e mesmo jeito de provar a tela; paleta, fontes (Bricolage Grotesque, Instrument Sans, JetBrains Mono) e ideia visual (canal de pedaços) são só deste projeto.
- **Cinco crates** (`nucleo`, `motor`, `cli`, `tela`, `app`) em vez de três: o domínio puro fica garantido pelo compilador e a tela compila e é testada sem a librqbit.
- **Oito estados** em vez dos seis pedidos: entram "buscando metadados" (magnet) e "concluído" (parou de semear), para a tela não mentir.
- **Fora da v1 por limite do motor:** limite por torrent, MSE, v2 puro, `.torrent` por URL.
- **Fora da v1 por tamanho:** controlar o app aberto pelo CLI, bandeja, registro como destino de `.torrent` e de magnet, proxy.
- **Sem `keyring` na v1:** não há senha para guardar. A regra do dono (senha no chaveiro) passa a valer no dia em que entrar proxy com senha.
- **UPnP desligado por padrão:** mexe no roteador da pessoa; ela liga em Ajustes.
- **`programa/bin/faxina` não lista este projeto:** a conferência de sobras usa `pgrep` e `lsof` nas portas 4250 a 4259.
- **O pedido do dono sobre o repositório do Insomnia** vale para o `requisita`; não muda nada aqui.

## Não testado no planejamento

Janela real do `eframe`, VoiceOver, disco cheio, o ataque de tracker hostil (a leitura sem teto foi conferida no código, o ataque não foi executado), dezenas de torrents ao mesmo tempo, Windows e Linux.

## 23/12/2026, revisão do plano

O plano foi reprovado com 12 pontos. Cada um foi conferido no código da librqbit 9.1.0 (os trechos citados existem e fazem o que a revisão diz) e todos procedem. Os números medidos são da revisão; aqui só o código foi lido, e a falha do `$VEZ` no zsh foi repetida. Nenhum ponto foi rejeitado por inteiro. O que foi aceito está em `objetivo.md`, `arquitetura.md` e `plano.md`; abaixo, só o que saiu diferente do sugerido e as partes rejeitadas, com o motivo.

### Aceitos como sugerido

- **Ratio acumulado (2):** soma de diferenças, leitura antes de `pause`, `delete` e `fechar`, testes de duas pausas e de 10 ciclos.
- **Queda de energia (3):** marca de sessão aberta; fechamento sujo apaga os `.bitv`. "Perder a energia" continua no objetivo, com o custo declarado: conferência completa depois de qualquer queda.
- **Cópia do `.torrent` (4):** `torrents/<hash>.torrent`, escrita antes de adicionar e apagada só ao remover.
- **Comandos de prova (10):** escritos por extenso, sem variável.
- **README na T8 (11):** a T8 edita os limites em `README.md`, `README.en.md` e `docs/primeiras-tarefas.md` a partir de `docs/medicoes.md`.
- **Regras do Windows (12):** só no Windows, recebidas por parâmetro no `nucleo::caminho`.

### Aceitos com ajuste

- **Arquivo da pessoa (1).** Os quatro itens entraram. Ajustes:
  - A confirmação chega pelo erro `DestinoOcupado` de `adicionar`, e não por uma conferência separada feita enquanto a prévia está aberta. Motivo: um caminho só para a janela e para o CLI, sem método novo no contrato; o aviso aparece ao clicar em Adicionar, com a lista e a caixa de confirmação.
  - Regra a mais: arquivo existente maior que o do torrent é recusado sempre, mesmo com a confirmação, porque a librqbit o cortaria.
  - A conferência vale para todos os arquivos do torrent, não só os escolhidos: a librqbit abre todos.
  - "Remover apagando" deixou de usar o apagar da librqbit: o motor apaga arquivo por arquivo.
- **Tracker sem teto (5).** Corrigido na v1 com a cópia local e o critério 14 novo. Ajustes: a cópia entra na T1 sem alteração (para `Cargo.toml` e `Cargo.lock` ficarem parados depois) e a correção na T9, não na T2. **Rejeitado:** o time propor a correção no upstream. Motivo: é publicar em nome do dono, e a regra do programa é sem push e sem publicar. O diff fica pronto em `terceiros/librqbit-tracker-comms/ALTERACOES.md` e o envio está em "Depende do dono".
- **Falha que não aparece (6).** Toda ação devolve `Result`. No lugar de "conferir se os caminhos sumiram depois do `delete`", o apagar passou a ser nosso, então o erro de cada arquivo vem direto do `remove_file`.
- **Magnet pendente (7).** Seguiu a sugestão ("parado" com "Escolher pasta e arquivos"; o CLI grava a `Adicao`). Custo no contrato: `Fonte::Pendente(Id)`, `adicionar_magnet` e `Resumo.aguarda_escolha`.
- **"Verificando" que mente (8).** A regra sugerida usava só a nossa intenção. Não basta: a librqbit devolve `Initializing { paused: true }` também para o torrent adicionado parado, que está conferindo de verdade, e todo torrent nosso é adicionado parado. Com a regra só pela intenção, quem está conferindo apareceria como "na fila". O fato usado é "conferência interrompida": o motor sabe que chamou `pause` durante `Initializing`. A linha de `Paused` incompleto pausado pela meta entrou, e `escolher_arquivos` limpa a meta.
- **Divisão da T2.** A revisão pôs quase tudo na T2. Ela foi dividida: T2 cuida de não perder arquivo nem torrent; a T9, nova, cuida de fila, ratio, limites, tracker e demo. São nove tarefas, o máximo permitido.

### Rejeitado em parte

- **Torrent sem pares prende a fila (9).** Das duas saídas oferecidas, ficou a segunda: limite declarado no README, "sem pares" na linha e dica no detalhe. **Rejeitada** a primeira (não contar como ativo quem está há minutos sem receber). Motivos: pular sozinho inicia e pausa outros torrents a cada mudança, e cada pausa derruba conexões e zera o contador do motor, justo o ponto frágil do item 2; é mais um estado com relógio para testar; e o qBittorrent, por padrão, também conta o torrent lento. Fica em `docs/primeiras-tarefas.md`.

### Decididos junto, fora da lista da revisão

- Concluído que a pessoa não pausou semeia sem ocupar vaga da fila. O texto antigo deixava "concluído" para sempre quem terminava a conferência fora das vagas.
- `retomar` num torrent concluído pela meta vira "semear sem meta". Sem isso o botão não faria nada.
- Nome de torrent vazio usa o info hash como pasta.

