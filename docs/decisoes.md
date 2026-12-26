# Decisões

> **Nota de 26/12/2026.** Cada entrada vale para a data dela. O que elas dizem não ter rodado no GitHub já rodou: CI em macOS, Linux e Windows ([51937408953](https://github.com/edsuuu/seedpace/actions/runs/51937408953)) e Pages ([51907187537](https://github.com/edsuuu/seedpace/actions/runs/51907187537)). O estado atual está em [validacao.md](validacao.md) e em [Pendências](#pendências).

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


## 23/12/2026, T1 (fio de ponta a ponta)

### Contrato

- **`Id` é um tipo próprio de 20 bytes**, copiável, que vira texto hexadecimal no JSON e na tela.
- **`ArquivoPrevia` e `ArquivoDetalhe` levam `indice`.** Torrent híbrido tem arquivos de preenchimento que não vão para o disco e não aparecem na lista; sem o índice, "baixar o segundo" apontaria para o arquivo errado.
- **`ArquivoDetalhe.ja_existia`** entrou porque o diálogo de remover precisa listar os arquivos que vão ficar.
- **`Erro` implementa `Display` à mão** e a `thiserror` saiu da lista de dependências: o `nucleo` evita dependência, e nenhuma outra crate define erro.
- **Pasta própria pelo formato do torrent, não pela contagem.** Torrent em formato de pasta com um arquivo só também vai para `<pasta>/<nome>`, como nos outros clientes. Só o torrent de arquivo solto vai direto para a pasta.

### Fila

- **Quem está conferindo não ocupa vaga nem recebe ação.** Ainda não se sabe se está completo; contar como download pausaria outro torrent à toa a cada abertura.
- **`Paused` incompleto com intenção "rodar" aparece como "na fila".** É o intervalo entre o fim da conferência e a próxima decisão da fila; a tabela da arquitetura não cobria.
- **`fila::ao_retomar`** decide "semear sem meta" pela meta atingida, não por quem pausou. Assim também funciona para quem a pessoa pausou depois de bater a meta.

### Motor

- **A conferência do destino entrou já na T1** (arquivo existente, maior, de outro torrent, link simbólico para fora), com teste. O plano a deixava para a T2, mas a sessão restaurada pela librqbit sempre abre com `overwrite: true`, e um motor mínimo que corta arquivo alheio não serve nem como etapa. Ficam para a T2 a cópia do `.torrent`, `ja_existiam`, a trava de instância e a marca de sessão.
- **`.torrent` com pedaço de tamanho zero ou mapa de pedaços que não bate com o tamanho é recusado por nós.** Pelo código, a librqbit 9.1.0 divide por esse tamanho sem conferir (`lengths.rs`, `Lengths::new`) e entraria em pânico.
- **Torrent de arquivo solto sem `name` é recusado.** A librqbit gravaria em `torrent-content`, e a conferência do destino olhava outro nome: um arquivo da pessoa com esse nome era cortado. O `name` é obrigatório no formato, então recusar custa menos que inventar um nome.
- **Torrent com dois nomes que o disco trata como um só é recusado, em qualquer sistema.** `IMG.jpg` e `img.jpg` viravam um arquivo no macOS e o app dizia 100%. O mesmo acontecia com `é` composto e decomposto. A comparação foi conferida contra o APFS com 28 mil nomes de um caractere. Custo: no Linux, um torrent legítimo com `Makefile` e `makefile` na mesma pasta também é recusado; aceitar exigiria descobrir como é o disco de destino, que pode ser um pendrive.
- **Torrent que já está na lista, pedido com outra pasta ou outros arquivos, é erro.** Antes voltava `Ok`, e o CLI dizia 100% e saía com 0 sem baixar o que a pessoa pediu. Mudar o item em silêncio foi descartado: trocar a pasta de um torrent em uso move ou abandona arquivos. O pedido igual continua `Ok`, para o mesmo comando poder rodar de novo; `usar_existentes`, `parado` e `no_topo` não entram na comparação.
- **`icu_normalizer` entrou no `nucleo`** para essa comparação. Já vinha compilada por outra dependência, não faz E/S, e a conferência de nomes continua num lugar só.
- **Magnet, pausar, retomar, remover e a aplicação da fila não existem ainda.** `previa` de magnet devolve erro com essa explicação. Torrent adicionado começa na hora, sem esperar vaga.
- **`Resumo.canal` vem vazio** até a T9 trazer o mapa de pedaços.
- **`enviado` já soma por diferenças, mas só em memória:** volta a zero ao reabrir até a T2 e a T9 gravarem.
- **Log desligado por padrão no CLI** (`CORRENTEZA_LOG` liga): o log da librqbit pode trazer a URL do tracker, que às vezes tem chave pessoal.

### Workspace

- **`rust-toolchain.toml` pede `stable`, e `rust-version` exige 1.97.1.** Fixar o canal em `1.97.1` faria o `rustup` baixar de novo a mesma versão que já está instalada como `stable`.
- **`egui` com `default_fonts` por enquanto.** As fontes do projeto são da T3; sem nenhuma fonte a janela não mostra texto. Quem embutir as três fontes tira a feature do `Cargo.toml` da raiz.
- **`eframe` com `clipboard`**, que não estava na lista: sem ela, Cmd/Ctrl+V não cola magnet na janela.
- **`image` também no `app`**, para o `--print` gravar o PNG.
- **Trava das portas de teste sem arquivo:** quem consegue abrir o tracker em 4250 tem a vez.
- **Commits sem linha de coautoria**, como pede a skill `style-edsu`.

### Não testado na T1

- Windows e Linux: nada foi compilado nem aberto. No Windows, `canonicalize` devolve o caminho com o prefixo `\\?\`, que vai aparecer na coluna da pasta.
- Rede pública: sem `--so-local`, o CLI e a janela ligam DHT e LSD com porta sorteada. O código existe e nunca foi executado.
- `criar` sobre pasta com nome de arquivo que não é UTF-8 (possível no Linux): pelo código, a librqbit entra em pânico (`osstr_to_bytes`).
- Dois processos com a mesma pasta de estado: a trava de instância é da T2. Até lá, só a porta ocupada impede.

## 23/12/2026, T3 (interface)

### Fontes e ícones

- **As fontes vieram de cópias que já estavam nesta máquina**, não do repositório dos autores: Bricolage Grotesque e Instrument Sans dos pacotes Fontsource, JetBrains Mono NL do pacote Nerd Fonts, Phosphor da crate `egui-phosphor`. Baixar arquivo pede autorização do dono. Versão, SHA-256, licença e como refazer estão em `assets/README.md`. O texto da licença MIT do Phosphor foi montado com a linha de copyright que está dentro da fonte, porque o arquivo original não estava no disco.
- **`default_fonts` continua ligada.** As três fontes não têm cirílico nem grego, e nome de torrent vem em qualquer alfabeto; as do egui ficam como reserva. Contraria a nota da T1, que previa tirar a feature. Chinês, japonês e coreano ainda aparecem como quadrados: a T5 pode ligar as fontes do sistema.

### Lista

- **A lista é uma parada só de Tab**; dentro dela andam as setas. Com 10.000 itens, uma parada por linha prenderia quem usa teclado.
- **O Tab volta para a linha do cursor, mesmo que ela tenha saído da vista.** A lista rola até ela. Antes o foco parava na primeira linha visível e Espaço agia na outra, escondida. Selecionar a linha visível também resolveria, mas apagaria uma seleção de vários itens só de passar o Tab. Quando é o leitor de tela que foca uma linha, a seleção vai para ela.
- **Esc no filtro e o fim de um diálogo também levam o foco à linha do cursor**, rolando até ela. Depois de um diálogo, só se ainda houver algo selecionado: focar o vizinho de um torrent removido selecionaria quem ninguém escolheu.
- **O filtro solta da seleção quem ele esconde.** Senão Delete remove um torrent que a pessoa não está vendo.
- **Depois de remover, o cursor vai para o vizinho, mas nada fica selecionado**, para o próximo Delete não acertar quem ninguém escolheu.
- **Na janela mínima, "buscando metadados" vira "metadados" e "aguardando escolha" vira "aguardando"**, e a lateral mostra só ícone e conta. O leitor de tela continua ouvindo o texto inteiro. Sem isso o nome do torrent ficava com 92 pontos; ficou com cerca de 170.
- **Contas acima de 999 são abreviadas na lateral estreita** ("2k"), arredondando para baixo. O número exato está no nome acessível.
- **Canal sem mapa mostra o progresso** como água da esquerda para a direita, porque `Resumo.canal` só chega na T9.

### Diálogos

- **"Remover" só tira da lista.** Apagar os arquivos é da T5, junto com a lista do que fica. O foco abre em "Cancelar".
- **"Ajustes" tem só tema e reduzir movimento**, o que esta tarefa precisava para ser provada. A T5 completa.
- **`Pedido::Detalhar` não é emitido ainda**: não existe painel para mostrar a resposta.

### Provas

- **As imagens são comparadas só no macOS**, porque a suavização do texto muda entre sistemas. Quem muda a tela de propósito roda com `UPDATE_SNAPSHOTS=1` e olha o resultado.
- **O teto de 4 ms por quadro vale no `--release`.** Medido: 0,26 ms parado, 0,52 ms com tudo selecionado, 1,33 ms com retrato novo a cada quadro. É o tempo de montar a tela, sem a placa de vídeo. Em debug o teste aceita 2 s, só para pegar travamento: os 200 ms de antes estouravam com a máquina disputada (199 a 349 ms com carga perto de 115). Quem prova que só as linhas à vista são desenhadas é a contagem delas, que não depende de relógio.

### Não testado na T3

- Mouse e teclado na janela de verdade. Ela abriu e se fotografou com esta tela pela `scripts/fumaca.sh`, a 1280x800 no tema escuro; clique, teclado, tema claro e os outros tamanhos foram conferidos só no `egui_kittest`.
- VoiceOver, NVDA e Orca. Os testes conferem a árvore de acessibilidade, não a fala.
- Windows e Linux.

## 23/12/2026, T2 (motor que não perde arquivo nem torrent)

- **A librqbit não restaura mais a sessão dela.** O plano mandava comparar as duas listas ao abrir. Pelo código, restaurar sozinha ela recria pasta que sumiu, corta arquivo que cresceu com o app fechado e trava a abertura buscando nos pares um `.torrent` que faltasse. Agora só o nosso estado vale, e cada torrent passa pela conferência do destino ao abrir. O `.bitv` continua lá, então a retomada rápida não se perdeu.
- **Todo torrent entra parado na librqbit** e o laço o inicia, em até 500 ms depois da conferência, chamando `fila::decidir` sem limite de vagas. A T9 só troca as regras.
- **Pasta do torrent que já existiu e sumiu é erro**, mesmo que a pasta escolhida ainda exista. Baixar tudo de novo em silêncio atrapalharia quem só moveu a pasta. Criar a pasta vazia e tentar de novo baixa outra vez.
- **`fechar` faz `sync` dos arquivos escritos na sessão** antes de desligar a marca. Sem isso, faltar energia logo depois de fechar daria o mesmo estrago da queda. Com muitos arquivos pequenos pode passar dos 5 s; aí a marca fica e a próxima abertura confere tudo.
- **Remover grava a lista antes de apagar.** Se o processo morrer no meio, sobra arquivo no disco, e não um torrent que volta a baixar o que foi apagado.
- **Remover apagando com o disco desligado devolve `NaoApagados`.** "Arquivo não existe" ali não quer dizer apagado.
- **Torrent adotado da librqbit conta todos os arquivos como já existentes**: não dá para saber o que havia antes, então remover apagando poupa os não escolhidos.
- **Pedido novo para magnet ainda sem metadados substitui o guardado.** Nada foi escrito, e o último pedido é o que a pessoa quer.
- **Mudar os arquivos durante a verificação é erro** com "espere a verificação terminar": a librqbit não aceita a troca nesse momento.
- **Pasta de estado recebe 0700 mesmo se já existia.** Quem aponta `--estado` para uma pasta sua muda a permissão dela.
- **`serde` e `serde_json` entraram no motor**, já travadas no workspace.
- **O teste do CLI com magnet mudou de mensagem.** `correnteza baixar` com magnet já espera os metadados e baixa; a troca por `adicionar_magnet` é da T4.

Correções depois da revisão, as quatro reproduzidas antes de corrigir:

- **Torrent que falha ao entrar na librqbit perde o mapa de pedaços.** O mapa vale para o disco como estava no último fechamento. Com ele no lugar, a librqbit confere só uma amostra e dizia 100% com 100 KB zerados em 60 MB. A revisão achou isso em "Verificar de novo" e em remover e adicionar; "tentar de novo" e reabrir o app tinham o mesmo defeito, por isso a correção ficou no ponto por onde todos passam. Custo aceito: abrir o app com o disco externo desligado faz os torrents dele serem conferidos por inteiro na volta.
- **Sem a cópia do `.torrent`, o lugar inteiro do torrent conta como ocupado.** Pode recusar um destino que serviria; deixar passar sobrescreveria arquivos.
- **Antes de a librqbit aceitar o torrent, arquivo com conteúdo é da pessoa.** Vale para tentar de novo, para reabrir e para "remover apagando". O mesmo pedido com `usar_existentes` confirma.
- **O estado é gravado assim que a librqbit aceita o torrent**, e não só a cada 30 s. Senão, depois de uma queda, o que foi baixado pareceria arquivo da pessoa.

Segunda revisão, os dois achados reproduzidos antes de corrigir:

- **Ao fechar, o mapa de pedaços só fica para quem o disco confirmou.** Arquivo que sumiu era pulado, e o fechamento contava como limpo: com o disco externo de volta, um trecho perdido aparecia como 100%. Agora perde o mapa o torrent com arquivo ausente, com `sync` recusado ou "com erro". Este último caso apareceu num teste com uma imagem de disco desmontada à força no meio do download e remontada antes de fechar: os arquivos estavam lá, e o mapa ficaria. Falha de `sync` também deixou de custar a conferência dos outros torrents.
- **"Remover apagando" não apaga arquivo maior que o do torrent.** É o mesmo arquivo que o motor se recusa a abrir para não cortar. Ele volta em `NaoApagados`.

### Limites da T2

- **Disco que sai e volta com o app aberto, sem nenhuma escrita no intervalo,** não deixa sinal: o torrent continua "Semeando", os arquivos estão lá ao fechar e o mapa fica. Se os últimos trechos não chegaram ao disco antes de ele sair, a amostra da librqbit pode não perceber. "Verificar de novo" confere tudo. Notar a saída pediria manter mais um arquivo aberto por torrent, o que pesa no limite de arquivos abertos descrito abaixo.
- **Depois que a librqbit aceitou o torrent, o motor não sabe se um arquivo foi trocado.** Se a pessoa puser no lugar outro arquivo de mesmo nome, do mesmo tamanho ou menor, ele é tratado como pedaço ruim e baixado por cima.
- **Queda no instante entre a librqbit aceitar e a gravação do estado** deixa o torrent "com erro" pedindo confirmação dos arquivos dele mesmo. Nada se perde; o mesmo pedido com `usar_existentes` resolve.
- **Limite de arquivos abertos.** A librqbit mantém aberto cada arquivo de cada torrent. Com `ulimit -n 256`, que é o padrão do macOS para app aberto pelo Finder, um torrent de 300 arquivos ficou "com erro" ("Too many open files"); com o limite alto do terminal, concluiu. Resolver pede subir o limite no começo do `cli` e do `app`, com uma dependência nova. Precisa entrar antes da T8.
- **Com `usar_existentes`, o arquivo não escolhido pode receber o pedaço da divisa** com o vizinho. A pessoa confirmou que ele é do torrent; se não for, esse trecho muda.
- **Estado recuperado do `.bak` ou da librqbit só aparece no log.** O contrato não tem onde pôr o aviso.
- **Não testado:** Windows e Linux, falta de energia de verdade (a queda foi simulada com a cópia das pastas com o motor aberto), disco cheio, magnet pela DHT.

## 23/12/2026, T9 (motor em regime)

### Fila, meta e limites

- **`retomar` passa pela fila.** Iniciar direto deixaria um download a mais rodando até o ciclo seguinte pausar alguém, e cada pausa derruba conexões.
- **O menor limite de velocidade é 16 KiB/s.** Pelo código, a librqbit pede a cota de um bloco inteiro de 16 KiB por vez, e com limite menor o pedido volta como erro e a conexão cai. `configurar` recusa; valor menor que alguém escreveu à mão no `correnteza.json` vira 16 KiB/s.
- **Máximo de 0 downloads e meta que não é maior que zero são recusados.** Os dois parariam tudo sem dizer por quê.
- **Trocar o tema com o disco da pasta padrão desligado funciona.** A pasta só é conferida quando muda.
- **A rede de `--so-local` não é gravada.** A janela devolve a config inteira ao salvar qualquer ajuste. Sem separar as duas, um `--so-local` de teste desligaria a DHT para sempre.
- **O estado é gravado depois que a fila age**, junto com o enviado lido antes da pausa.

### Mapa e detalhe

- **`Detalhe.pedacos` tem uma célula por pedaço, até 480.** O contrato pedia "um valor por célula do canal grande" sem dizer quantas. 480 é 10 vezes o canal da linha e cabe na largura do painel.
- **`detalhe` responde em todo estado.** Sem os metadados ou sem a cópia do `.torrent`, as listas vêm vazias e o magnet é o que a pessoa colou, ou só o info hash. Assim o painel de um torrent com erro não vira outro erro.
- **O magnet é montado por nós.** O da librqbit não traz o nome nem codifica o endereço do tracker: um `&` no endereço o quebraria. Ele leva a chave pessoal que o endereço tiver, porque sem ela não serve; não vai para log nem para a lista.

### Tracker

- **O prazo de 30 s cobre o pedido inteiro**, da conexão ao último byte. Antes da correção, o teste mediu os 256 MiB lidos inteiros.

### Criar `.torrent`

- **`criar` falhava com origem de tamanho múltiplo exato do pedaço.** A librqbit acrescenta um hash a mais, e a nossa conferência recusava. É comum em imagem de disco; apareceu ao montar a demonstração. O hash a mais agora é cortado.
- **Pasta em que o último arquivo lido está vazio continua sem `.torrent`**, agora com o motivo na mensagem. Nesse caso a librqbit esquece o hash do último pedaço. Calcular aqui pediria uma dependência de SHA-1.

### Demonstração

- **`examples/demo` funciona sem argumento** e usa `target/demo`, que o Git já ignora. São três torrents (12, 24 e 48 MiB) com subida de 3 MiB/s, para o canal encher à vista: os três baixados juntos levaram 30 s.
- **Se a porta 4250 estiver ocupada, a demonstração espera até 5 minutos**, porque a porta é a trava entre os testes.

### Limites da T9

- **O que é enviado entre a leitura e a pausa não entra na conta.** São microssegundos: no pior caso, alguns blocos de 16 KiB por pausa. O acumulado nunca diminui.
- **Torrent que cai "com erro" perde até meio segundo de enviado**, o intervalo entre duas leituras.
- **Torrent recém-conferido pode rodar por um instante fora da ordem.** Quem está conferindo não ocupa vaga; se o de baixo termina primeiro, ele começa e é pausado quando o de cima termina.
- **Retomar durante a verificação um torrent que já bateu a meta** não conta como "semear sem meta", porque ainda não se sabe se ele está completo. Ele para na meta, e retomar de novo o faz semear.
- **Tracker que responde `interval` 0 recebe pedidos sem pausa.** É do código original da librqbit, que só tem piso no UDP. Não foi mudado porque a cópia só leva o teto e o prazo.
- **Não testado:** limite na rede de verdade, fila com dezenas de torrents e memória do processo durante o ataque do tracker (as duas últimas são da T6), Windows e Linux.

## 23/12/2026, T4 (linha de comando)

- **`lista` lê `retrato.json`**, que o motor passou a gravar na pasta de estado quando a lista ou um estado muda, junto de cada gravação do estado e ao fechar. O `correnteza.json` não serve: não tem progresso nem estado. O retrato é gravado antes de quem assina ser avisado; a primeira versão gravava depois e um teste de queda, que copia a pasta com o motor aberto, pegou o arquivo temporário sumindo.
- **`ultimo_retrato` e `previa_do_arquivo` são as duas funções novas do motor.** Ver a lista ou os arquivos de um `.torrent` não abre a sessão: não disputa a trava e não põe os torrents para rodar.
- **`arquivos` de um magnet entra e sai da lista**, porque é a busca de metadados do motor que o traz.
- **`--ate-ratio` vale só para o comando**: pausa o torrent ao atingir e sai. A meta do motor é global e fica gravada; mudar os ajustes de todos por uma opção de um download seria surpresa. Se a meta global for menor, ela vale. O torrent fica pausado como se a pessoa tivesse pausado.
- **`fila` conta a partir de 1**, como se lê; o motor conta a partir de 0.
- **`limite` com 0 tira o limite.** Sem opção, só mostra.
- **`verificar` espera a conferência terminar.** Sair antes a deixaria para a próxima abertura.
- **Com magnet, `baixar` sai com 1 quando todos os pedidos ficam com erro**, mesmo sem `--sair-ao-concluir`: a recusa do destino só chega com os metadados. O item continua na lista, com o motivo.
- **`serde_json` entrou no `cli`**, já travada no workspace.

### Limites da T4

- **`lista` mostra o progresso de até 30 s atrás** enquanto outro processo está aberto. Depois de `kill -9`, mostra o que o torrent era na última gravação.
- **`baixar` de um torrent que a pessoa já tinha pausado não o retoma**: fica mostrando "parado" até Ctrl-C. Use `retomar`.
- **`SIGTERM` não é tratado**: conta como queda, e a próxima abertura confere tudo.
- **Não testado:** Windows e Linux (os testes de `comandos.rs` e `queda.rs` são só para Unix), rede pública, Ctrl-C durante `arquivos` de magnet e durante `verificar`, cano fechado na saída.

## 23/12/2026, T5 (janela ligada ao motor)

- **O pedido do usuário sobre copiar o design do Insomnia é do `requisita`**, não daqui. Nada daquele projeto foi tocado.
- **O contrato da `tela` mudou**: `Entrada` leva o detalhe com o id de quem é, `resposta` (do último `Adicionar` ou `Configurar`) no lugar de `recusa`, e `ficam` (os arquivos que "remover apagando" deixa). `Pedido` ganhou `Desistir`, `ConferirRemocao` e `LimparAvisos`.
- **A fila de adicionar é da `tela`** (`Tela::abrir`): arquivo escolhido, solto, colado ou passado por argumento entra nela, um diálogo por vez, com "2 de 3". Repetido na fila entra uma vez.
- **Cancelar um magnet novo o tira da lista**; "Deixar buscando" fecha o diálogo e a busca segue. Magnet que já estava na lista nunca sai por um "Cancelar".
- **Adicionar e Ajustes só fecham por botão ou Esc.** Um clique fora não joga fora o que foi digitado.
- **A pasta da pessoa aparece como `~`**, na tela e nas imagens.
- **Painel de detalhe embaixo da lista, sempre presente quando ela tem itens**, para a lista não mudar de tamanho a cada seleção. Os dados ficam em duas colunas para caber em 960×600 sem rolar.
- **Remover só libera o "Remover e apagar" depois que a conferência do que já estava na pasta chega.** Ela é calculada na ponte: os escolhidos, que também são apagados, e os não escolhidos, que ficam.
- **O diálogo avisa; o motor não mudou.** Arquivo que já existia e foi escolhido continua sendo apagado, porque é do torrent. A revisão da T5 mostrou que o texto antigo ("que o Correnteza baixou") mentia e a pessoa perdia os originais. Poupar tudo o que já existia mudaria o contrato do motor (T2). Cada lista mostra quatro linhas e rola com o mouse, com a contagem na frase.
- **"Abrir pasta" de uma pasta com extensão só a mostra** (`open -R`): um torrent com uma pasta `x.app` seria executado.
- **Uma ação por vez, na ordem pedida**, numa tarefa da ponte; a busca de metadados e o detalhe correm à parte.
- **`--roteiro "passos"`** opera a própria janela (tecla, texto, colar, tema, tamanho, foto) para as evidências. `--fumaca` e `--print` são dois roteiros prontos. Entra por dentro do app, sem permissão de acessibilidade nem captura da tela. Nele a janela se desenha como focada, sem tomar o foco.
- **As fotos saem em 1x** (960×600 tem 960 por 600 pontos): em 2x seriam 25 MB a cada execução. O filme fica em 2x.
- **Tamanho maior que a tela é desenhado reduzido**, em passos de 0,05, e a imagem sai com o tamanho pedido. O script confere o tamanho de cada uma.
- **A janela começa em 960×600**, então 375 e 768 px não se aplicam; há um teste de que um tamanho minúsculo não derruba a tela. As imagens cobrem 960×600, 1280×800, 1440×900 e 1600×1000.
- **Motor: `id_do_magnet`**, para a ponte saber se o magnet é novo. E as mensagens de `.torrent` e magnet inválidos passaram a ser em português.
- **Dependências:** `rfd` 0.18.0 entrou no `app` (já prevista), `tempfile` nos testes dele.

### Limites e o que não foi testado na T5

- **Não testados**, porque pedem uma pessoa: os diálogos do sistema (abrir arquivo, escolher pasta, "já está aberto"), arrastar com o mouse de verdade, "Abrir pasta" no Finder, Cmd+V com a área de transferência real, VoiceOver.
- **Não testados:** Windows, Linux, rede pública.
- **Numa execução, a primeira, uma janela passou de 90 s e o script desistiu.** Não se repetiu em 8 execuções completas nem em 25 ciclos de abrir e fechar com download em andamento. A causa não é conhecida; o script agora diz qual processo travou.
- **A lista do que fica não prevê** arquivo que cresceu depois de baixado nem adição que falhou no meio. O motor não apaga nenhum dos dois.
- **As listas de remover não rolam pelo teclado.** Acima de quatro arquivos, quem não usa mouse sabe o total pela frase, mas não lê os nomes restantes.
- **No binário de debug o filme sai com poucos quadros**: numa execução, 5 em 2 s. O script grava 4 s e exige 5. Para o vídeo de demonstração, medir com `--release`, o que não foi feito.
- **Seguem fora:** limite de arquivos abertos, trocar a porta sorteada quando está ocupada, fontes para chinês, japonês e coreano.

## 23/12/2026, T7 (site, licença, comunidade, CI e README)

### Página

- **Ideia visual:** o canal de 48 trechos da janela, grande, refazendo o download gravado em `docs/evidencias/demo.jsonl`, com as cores, os 250 ms de chegada e os 700 ms da passada de `crates/tela`. Referências: a própria janela (`tema.rs`, `canal.rs`) e as imagens da T5. O qBittorrent serve só de referência de comportamento.
- **A janela fica abaixo do canal, não ao lado**, como o plano dizia. Ao lado, ela ficaria com pouco mais da metade do tamanho e o texto dela não daria para ler.
- **Um download só no canal:** `demo.jsonl` tem um torrent. A lista com vários aparece na imagem da janela.
- **`site/dados.js` é gerado** de `demo.jsonl` por `scripts/site-prints.sh`: `fetch` não abre arquivo local, e a página precisa funcionar sem servidor.
- **Claro e escuro seguem o sistema**, sem botão de tema. Os tokens usam `light-dark()`, que pede navegador de 2024 para cá.
- **O design system ficou em `docs/design-system.html`**, fora de `site/`, para não ir ao ar.
- **Fontes da página:** WOFF2 das mesmas versões do Fontsource que a janela usa (mesmos SHA-256 de `assets/README.md`), copiadas de outros projetos desta máquina, sem baixar nada.
- **A janela começa em 960×600**; 375, 768 e 1440 px valem para a página.

### Licenças, CI e README

- **Uma lista de licenças permitidas**, em `deny.toml`, lida pelo `cargo-deny` e por `scripts/licencas.py`.
- **Os binários do CI saem com os textos de licença** (`licencas.py --textos`), porque a MIT pede o aviso em cada cópia. Crates publicadas sem arquivo de licença aparecem só com o nome e a licença declarada. A busca vale para a crate inteira, porque as fontes do egui e o código C de terceiros trazem a licença em subpasta. Os textos das fontes sem "license" no nome são citados um a um, e `--confere` falha se os das fontes do egui sumirem.
- **`clippy` no CI sem `--all-targets`**, que é o que as tarefas anteriores conferiram.
- **O exemplo do README usa `--so-local`**: sem ele o cliente ligaria DHT e descoberta local.
- **`--pasta` que não existe falha** com "No such file or directory". Apareceu ao seguir o README; o README manda criar a pasta, e o conserto está em `docs/primeiras-tarefas.md`.

### Não testado na T7

- O CI e o GitHub Pages nunca rodaram. `cargo-deny` não está instalado nesta máquina. Os comandos de compilação do workflow não foram executados nesta tarefa, para não disputar `target/` com a T6.
- O exemplo do README foi seguido com os binários de depuração já compilados, não com `--release` nem a partir de um clone limpo (isso é da T8).
- A página foi conferida só no Chrome.

## 23/12/2026, T6 (provas de falha, segurança e carga)

### Defeitos que os testes acharam, todos corrigidos na raiz

- **Enxurrada de endereços de tracker:** o processo foi de 21 MiB para 2,7 GiB em 20 s, com cada resposta abaixo do teto de 1 MiB. Cota de 1.000 endereços distintos por tracker a cada 10 minutos, na cópia local de `librqbit-tracker-comms`.
- **`interval 0`:** 4.270 pedidos em 5 s. Mínimo de 1 s no tracker HTTP.
- **Link simbólico para a pasta de outro torrent:** a conferência comparava o texto do caminho e aceitava o segundo torrent. Os links são resolvidos antes de comparar.
- **Torrent com 600 arquivos e limite de 256 abertos:** "Too many open files". `Sessao::abrir` chama `try_increase_nofile_limit` da librqbit; CLI e janela passam por ali.

### Decisões

- **Cota por tracker, não por torrent:** com uma cota só, o tracker hostil gastaria a vez do bom. O custo é que muitos trackers hostis somam.
- **A janela de 10 minutos reabre a cota** porque a librqbit descarta o par cujo recuo se esgotou e só o tracker o traz de volta. A reabertura não tem teste.
- **Mínimo de 1 s, não 5 como no UDP:** basta para acabar com o laço e não alonga os testes.
- **Mapa de pedaços que diz "tudo pronto" não é corrigido:** a librqbit 9.1.0 ignora o hash errado na amostra ao reabrir. Vale a decisão da arquitetura (a pessoa usa "Verificar de novo"); está nos limites.
- **Os testes novos de rede ficam na suíte normal**, apesar da meta de 1 minuto: são provas de aceite, e fora dela o CI não as rodaria. Só a carga é `#[ignore]`.
- **A higiene de rede lê o código-fonte** dos testes e scripts. Pega os jeitos escritos de sair de `127.0.0.1`, não um valor montado em tempo de execução.
- **Quem espera o download num teste exige o estado `Baixando`.** Durante a conferência, `baixado` são os bytes conferidos (é o progresso que a tela mostra), e uma espera só pelos bytes aceita o retrato antes de baixar. Com a máquina carregada, a queda no meio falhava 7 vezes em 20 e o mapa de pedaços 1 em 10; com o estado, passaram 25 de 25 e 20 de 20. O valor publicado pelo motor não mudou.

### Não testado na T6

- Windows e Linux. Os testes novos usam link simbólico, `ps` e `ulimit` só em Unix, e o CI nunca rodou.
- O caminho UDP da cota não tem teste próprio: usa a mesma função do HTTP. Pela `librqbit`, cabe cerca de 2.700 endereços por resposta, no mínimo a cada 5 s.
- Memória com PEX ou DHT hostil, e com muitos trackers hostis no mesmo `.torrent`.
- Torrent com mais arquivos que o máximo do sistema, e caminho de profundidade enorme.
- Disco cheio de verdade: a máquina não foi enchida.
- Rede pública.


## 23/12/2026, T8 (QA no app real)

- **Tela do Mac bloqueada.** Tecla real e árvore de acessibilidade da janela não funcionam assim, e desbloquear não é com o QA. A janela foi operada por `--roteiro`; VoiceOver e árvore real ficaram "não testados".
- **HOME temporário** para rodar o README sem escrever na pasta de downloads da pessoa. O clone foi local, porque o repositório ainda não está no GitHub.
- **Critério com parte sem prova fica "não testado"** (1 e 12), mesmo com o resto passando.
- **O vídeo ficou em `site/midia/demo.mp4`, fora da página**, porque a T7 não deixou o lugar. Entrou depois: ver as correções da validação, abaixo.
- **Fila com máximo de 1 no vídeo**, gravado direto no estado antes de abrir, para a fila andar à vista.
- **A primeira tarefa 8 foi trocada:** subir o limite de arquivos abertos já foi feito na T6. No lugar entrou o teto dos pares de PEX e da DHT.
- **Não testado na T8:** Windows, Linux, CI, rede pública, disco cheio, diálogos do sistema, arrastar de verdade, Cmd+V com a área de transferência, VoiceOver.

## 23/12/2026, correções da validação (D1 a D4 e `--so-local`)

- **`--so-local` passou a cumprir o que diz.** Antes ele desligava DHT, LSD e UPnP, mas chamava os trackers do torrent e aceitava qualquer par. A outra saída era só corrigir os textos; ficou a que protege quem confia neles.
  - Tracker só é chamado com endereço `127.x.x.x` escrito na URL. `localhost` e `[::1]` ficam de fora: resolver um nome já pode sair do computador, e a sessão é só IPv4.
  - O filtro fica na cópia de `librqbit-tracker-comms`, porque a librqbit só sabe desligar todos os trackers. O modo chega lá por `tokio::task_local`, já que a librqbit não repassa opção nova.
  - Pares de fora são barrados em dois lugares: na mesma cópia, porque o magnet conecta sem olhar a lista de permitidos, e nessa lista (`librqbit/so-local.txt`, na pasta de estado), que cobre o PEX.
  - Os trackers recusados continuam no torrent e voltam a valer sem a opção.
  - `librqbit-tracker-comms` e `url` viraram dependências diretas do motor, e `futures` dos testes dele. As três já estavam no `Cargo.lock`.
- **Listas dos diálogos rolam pelo teclado** com uma função só, `componentes::rolavel`. A área só recebe foco quando o conteúdo não cabe, para não criar parada vazia no Tab.
- **Tab na ordem de leitura.** Os grupos encostados à direita são desenhados da esquerda para a direita (`componentes::em_ordem`). Nos diálogos, "Remover" vem depois de "Cancelar": o teste e o `scripts/evidencias.sh` que contavam com a ordem antiga mudaram a tecla, não o que conferem.
- **Vídeo na primeira dobra** no lugar da imagem parada, que virou a capa dele. Não toca sozinho e só é baixado quando a pessoa manda. A janela no tema claro foi para a seção dos estados.
- **Teste da página em `qa/`**, com `@playwright/test` 1.66.1 travado. Fica fora de `site/`, que é publicado inteiro. Os arquivos saem do disco pelo próprio teste, sem servidor nem porta: com `python3 -m http.server`, 1 dos 87 casos caiu por conexão recusada, não pela página.
- **Não testado:** PEX com um par real de fora (só a lista de permitidos foi conferida), o job novo do CI, VoiceOver.

## 24/12/2026, código em inglês e nome Seedpace

- **O estado gravado pelo Correnteza não é lido (mudança declarada).** Os nomes no disco mudaram junto com o código: pasta padrão `Seedpace`, `seedpace.json` e `.bak`, `snapshot.json`, `lock`, `.corrupt`, `librqbit/session.json.previous` e `librqbit/local-only.txt`. As chaves dentro deles também. Ler o formato antigo pediria um leitor só para isso, e não há versão lançada. Os arquivos antigos não são mudados nem apagados. Com `--state` na pasta antiga, os torrents voltam parados pela lista da librqbit, que não mudou de nome, e são conferidos por inteiro. Coberto por `old_format_state_is_left_untouched`.
- **As chaves e os estados do `--json` ficaram em inglês**, sem nome antigo ao lado. Estão todos em [cli.md](cli.md).
- **O que a pessoa lê continua em português:** ajuda dos comandos, saída em texto, mensagens de erro e a janela. Nomes de código, testes, mensagens de teste e log são em inglês; comentários e documentos, em português.
- **Conteúdo de exemplo não mudou** (`fotos-da-serra`, `disco-ao-vivo-flac`, `distribuicao-exemplo.iso`): é nome de arquivo inventado, como o de uma pessoa, não código.

## 25/12/2026, CI na branch de trabalho

- **O CI roda em `push` de `work/**`, além da `main` e dos PRs.** `workflow_dispatch` só vale com o arquivo na `main`, e esperar um PR deixaria a branch sem prova. O macOS só entra na `main`: conta dez vezes nos minutos do repositório privado e é onde o desenvolvimento já é testado. Um envio novo cancela a execução anterior da mesma branch.
- **A página saiu para `page.yml`**, filtrado por `site/**` e `qa/**`. O `ci.yml` ignora essas pastas, `docs/**` e os `.md` da raiz. Consequência: um envio que só mude `licencas-terceiros.md` ou as imagens de `docs/evidencias/design`, que os testes leem, não roda o CI sozinho.
- **O Playwright guarda foto de cada caso** e um `results.json` em `qa/resultados`, que sobem como o artefato `page-results`.
- **RUSTSEC-2026-0293 (ringbuf 0.4.8) ignorado em `deny.toml`.** A correção está na 0.5.2, e a `librqbit-utp` 0.7.0, usada pela `librqbit` 9.1.0, exige `^0.4.7`. uTP não é uma feature da `librqbit`: não dá para tirar a crate da compilação. Conferido no código das duas:
  - O erro libera a memória duas vezes quando o `Drop` de um elemento entra em pânico dentro de `skip` ou `clear`. A `librqbit-utp` chama `skip` em `stream_tx.rs`, mas o buffer é `SharedRb<Heap<u8>>`, os bytes a enviar. `u8` não tem `Drop`, então não há o que entrar em pânico.
  - O Seedpace também não chega lá: a `librqbit` escuta em `ListenerMode::TcpOnly` por padrão, o motor não muda isso, e sem soquete uTP ela não conecta por uTP.
  - Rever quando a `librqbit` atualizar, ou antes de ligar uTP.
- **O aviso `override toolchain ... musl is not installed` no log do `cargo-deny` não é a falha.** A action consulta o toolchain, não acha o do `rust-toolchain.toml`, instala e segue; quem reprovou foi o aviso do ringbuf.
- **`cargo test` no CI usa `--no-fail-fast`.** Sem isso ele para na primeira suíte que falha, e o Windows nunca tinha chegado às últimas.

### O que o CI provou na branch

| Execução | Commit | Job | Resultado |
|---|---|---|---|
| CI `51867806138` | `c08b041` | `code (ubuntu-latest)` | falhou: 1 teste esperava em inglês uma mensagem que continua em português |
| | | `code (windows-latest)` | falhou: 1 teste da janela esperava o caminho com `\\?\` |
| | | `dependencies` | passou |
| Page `51867806201` | `c08b041` | `page` | passou: 87 casos nos três navegadores, com 87 fotos em `page-results` |
| CI `51870366721` | `5c78144` | `code (ubuntu-latest)` | passou: 216 testes, 3 de carga ignorados, em 28 min |
| | | `code (windows-latest)` | passou: 190 testes, 3 de carga ignorados, em 32 min |
| | | `dependencies` | passou |

- **As duas falhas do motor no Windows tinham duas causas.** O prefixo `\\?\` já estava corrigido no motor. Faltava o nome curto: no GitHub, o `TEMP` é `C:\Users\RUNNER~1\...`, e o motor devolve o nome inteiro. O `temp_dir` dos testes agora entrega o caminho já resolvido.
- **O artefato `seedpace-Windows-X64` tem `seedpace.exe` e `seedpace-app.exe`**, com as licenças. Baixado e conferido.

### Ainda sem prova

- macOS no GitHub com o código em inglês: fica para a `main`. Aqui, no macOS, passaram os testes do motor e do aplicativo.
- A janela aberta em Windows e Linux: o CI compila e roda os testes, mas não abre o programa.
- O que só roda em Unix (links simbólicos, permissões, limite de arquivos abertos) não tem teste no Windows, e por isso lá são menos testes. As imagens da janela só são comparadas no macOS.

## 25/12/2026, janela em inglês e Schibsted Grotesk

- **Testes de `seedpace-ui` e `seedpace-app`: 71 antes, 71 depois.** Antes passavam 55. As 16 falhas eram os testes de imagem: o tema já se chamava `dark` e `light` no código, e os arquivos ainda eram `escuro` e `claro`. As 60 imagens geradas eram iguais às guardadas, byte a byte; bastou renomear. Depois passam as 71.
- **A renomeação não mudou a tela.** Com a fonte antiga, 54 das 60 imagens bateram com as de antes. As outras 6 (`settings` e `add-no-way-out`) diferem só na palavra "Correnteza", que virou "Seedpace".
- **`prova` virou `automation`, e `ponte` virou `bridge`.** `proof` e `test` diriam outra coisa: o módulo opera a janela por um roteiro.
- **Tela, diálogos, lista, árvore, detalhe e componentes mudaram num commit só.** São um `impl Screen` repartido em arquivos, e pela metade não compila. Os outros módulos têm um commit cada.
- **Opções do app:** `--fumaca`, `--roteiro` e `--filme` viraram `--smoke`, `--script` e `--record`, sem apelido para as antigas. Os passos do roteiro são `wait`, `frames`, `key`, `text`, `paste`, `theme`, `size`, `shot` e `quit`. `--record` grava `frame-NNNNN.png` e `frames.txt`.
- **`scripts/fumaca.sh` e `scripts/evidencias.sh` já chamam as opções novas**, e os dois rodaram com a janela real.
- **Schibsted Grotesk 600 no lugar da Bricolage Grotesque**, do pacote npm `@fontsource-variable/schibsted-grotesk` 6.0.0, conferido com o `integrity` do registro. Recortes `latin` e `latin-ext`, eixo `wght`. Vale para o nome no detalhe, os títulos de diálogo e a tela vazia. O site ainda usa a Bricolage, com a cópia e a licença dele em `site/fontes/`.

## 25/12/2026, scripts em inglês e imagens refeitas

- **`fumaca.sh`, `evidencias.sh` e `licencas.py` viraram `smoke.sh`, `evidence.sh` e `licenses.py`.** Os textos para a pessoa continuam em português, e as opções `--confere` e `--textos` também. A saída de `--textos` é igual à de antes, byte a byte.
- **`site-prints.sh` foi apagado:** abria o Chrome sem janela no Mac, o que está proibido. A foto da página vem do Playwright no GitHub. `site/dados.js` fica como está até a página ser refeita.
- **`evidence.sh` não chama mais a fila `vez`.** Ela é da máquina de desenvolvimento, não do projeto: quem precisa roda o script inteiro dentro dela.
- **`evidence.sh --video` regrava `site/midia/demo.mp4`.** O roteiro do vídeo anterior não estava guardado e teve de ser refeito. Grava com o binário `--release`, uma vaga na fila e 2 MiB/s de limite: 52 s, 515 quadros. Revisto em dois quadros por segundo.
- **As cenas das imagens usam os nomes das imagens de teste:** `window-add-existing`, `window-add-many`, `window-add-rejected`. São 34, e as seis da página são cópia delas.
- **O teste de higiene procura `$binaries/seedpace` nos scripts.** Com o nome antigo da variável ele não acharia chamada nenhuma e falharia.
- **A página antiga só trocou o nome do produto, as imagens e os comandos de exemplo.** O desenho muda na etapa dela.

## 26/12/2026, página nova

- **Ideia: ler a página é baixar o torrent.** Num torrent os pedaços chegam fora de ordem, de várias pessoas. A dobra é o mapa de 768 pedaços e quatro linhas de torrent, que são as seções. Referências: a própria janela do seedpace (barra de botões, linha de 28 px, ícone e palavra por estado) e o mapa de pedaços do detalhe. Nada veio de site de terceiro. O desenho segue a ficha de design do projeto: Schibsted Grotesk na página inteira, grafite e turquesa, sem cartão.
- **Tamanho do pedaço pela largura.** Grade CSS com `aspect-ratio: 1` e 1 px de vão: 28 px em 1440, 13 px em 375 e 11 px em 320. As colunas mudam com a forma da tela, para o mapa passar da metade da dobra: 48 x 16 em tela deitada, 32 x 24 em tela em pé a partir de 600 px, 24 x 32 abaixo disso. A ficha pedia 48 colunas já em 768 px, mas em pé isso dava um quarto da dobra.
- **Em 1024 x 768 o mapa fica com 42% da dobra**, não com mais da metade. Com 768 pedaços quadrados, a outra divisão possível (32 x 24) tomaria a tela toda e esconderia as quatro linhas.
- **O mapa preso não muda de tamanho.** Ele é `position: sticky` com o alto negativo: rola até sobrarem as duas últimas fileiras abaixo da barra. Só CSS, sem medir nada por JavaScript.
- **Os pedaços vêm em grupos de 1 a 6**, sorteados com semente fixa. Um a um, o mapa virava chuvisco. A conta começa em 312, vai com a rolagem e não volta: pedaço que chegou não se apaga.
- **`compilar-e-usar` já vem aberta.** Com as quatro fechadas a página cabia na tela, não havia o que rolar e o mapa nunca enchia. Sendo a última, as quatro linhas continuam na dobra, e a primeira frase dela diz o que é o seedpace.
- **O vídeo está dentro dessa linha**, com `preload="none"` e controles. O critério 24 do objetivo o pedia na primeira dobra; a ficha põe o mapa lá.
- **Os limites também estão nela**, para o botão "Limites" funcionar sem JavaScript.
- **Os números da primeira linha são medidos.** 343,1 KiB/s é o que a janela mostrou baixando `distribuicao-exemplo.iso` (768 pedaços de 64 KiB), com o limite em 600 KiB/s; está na imagem que serve de capa do vídeo. O tempo é a conta do que falta nessa velocidade.
- **Linha de 28 px só com mouse.** No celular, ou com `pointer: coarse`, 44 px. Botões e links têm 44 px sempre.
- **Algarismo de largura fixa só no contador.** Na Schibsted, `tabular-nums` também alarga vírgula e ponto, e o texto ficava com espaços sobrando.
- **Saiu:** o título gigante, o parágrafo ao lado dele, a janela na dobra, o download gravado em `dados.js`, a janela no tema claro, a Bricolage e a Instrument Sans. Três imagens que a página não usa mais foram apagadas de `site/`; as originais seguem em `docs/evidencias/design`.
- **Ícones Phosphor em SVG dentro do HTML**, os mesmos da janela, com a licença em `site/icons/`.

### Prova

Página `51887655483`, commit `538e9e2`: 114 casos passaram em Chromium, Firefox e WebKit. São 72 de largura, tema e movimento (320, 375, 768, 1024, 1440 e 1920 px), 18 de rolagem, 6 sem JavaScript, 6 de links, 6 do design system, 3 do vídeo e 3 de teclado. As fotos `site-*.png` de `docs/evidencias/design` são dessa execução, no Chromium.

CI `51887655502`, no mesmo commit: Windows e dependências passaram de primeira. No Linux, `saved_request_rejected_by_the_destination_fails_and_accepts_another_dir` esperou 60 s pelos metadados do magnet e falhou; repetido sem mudar nada, passou. O motor e o teste são os mesmos da execução `51870366721`, que passou: é um teste intermitente. A causa está na seção seguinte.

Sem prova: leitor de tela ouvido, celular de verdade e a página publicada.

## 26/12/2026, documentos e validação

- **O teste intermitente do magnet era corrida no apoio dos testes.** `start_seeder` voltava com o torrent "concluído", ainda parado na librqbit, que recusa conexão de torrent parado. A busca do magnet tenta cada par uma vez a cada 2 minutos, e o teste espera 60 s. Agora `start_seeder` espera "semeando". Vale para os testes do motor e da linha de comando, que usam a mesma função.
- **`docs/plano.md` e `docs/objetivo.md` não foram reescritos.** São o que foi aprovado em 23/12. O plano ganhou uma nota com a tabela de nomes antigos e novos, e o objetivo aponta para ela.
- **`docs/arquitetura.md` descreve o código de hoje:** módulos, contrato, opções e dependências foram conferidos com o código, e a linha "Porta ocupada" dizia que o app sorteia outra, o que ele nunca fez.
- **A validação de 24/12 foi para `docs/evidencias/`**, como registro. `docs/validacao.md` tem só o que rodou agora, e critério sem repetição não vira "passou" por herança.
- **A abertura do README usa a imagem de `docs/evidencias/design`**, não a de `site/media`, que é a capa do vídeo da página.
- **`converter.swift` passou para o inglês.** A conversão da Schibsted com o antigo e com o novo sai igual, byte a byte.
- **O id da execução do CI fica escrito nos READMEs e na validação.** Gravar o id muda só `.md`, que o `ci.yml` ignora: o commit que o CI provou tem o mesmo código do último.

## Pendências

O que ficou de fora, em 26/12/2026.

### Resolvido em 26/12/2026

- A branch está na `main`: o CI passou em macOS, Linux e Windows ([51937408953](https://github.com/edsuuu/seedpace/actions/runs/51937408953)) e o Pages publicou ([51907187537](https://github.com/edsuuu/seedpace/actions/runs/51907187537)).
- **Uma linguagem por projeto:** o dono autorizou manter os scripts em Python. `licenses.py` fica. `converter.swift` também fica: só converte as fontes de WOFF2 para TTF, à mão, no macOS, e não entra na compilação nem no programa. `qa/` é Node porque o teste da página usa o Playwright.

### Depende do dono

- Repositório público desde 26/12/2026. Os três commits antigos com linha de coautoria não estão no histórico enviado.
- O primeiro download em rede pública, com DHT e tracker reais.
- Ouvir a janela com o VoiceOver, que muda ajuste do Mac.
- Abrir a janela em Windows e em Linux.
- Assinatura e notarização para macOS e Windows.
- Enviar ao projeto `rqbit` a correção do tracker. O diff está em `third_party/librqbit-tracker-comms/ALTERACOES.md`.
- Vídeo na primeira dobra: o critério 24 pede, a ficha de design tirou. Vale a ficha.

### Parece errado e não foi mexido

- **Magnet com um par só demora 2 minutos para tentar de novo.** Se a primeira conexão falhar, a librqbit não repete o par na mesma busca, e o motor recomeça a cada 120 s (`FETCH_TIMEOUT`, em `crates/engine/src/rqbit.rs`). Com vários pares quase não aparece. Diminuir o prazo muda o comportamento da busca.
- **`--until-ratio` pode passar um pouco do alvo**, porque o ratio é conferido a cada volta do laço.
- **`seedpace create` guarda os arquivos na ordem do disco**, sem ordenar, e os índices de `--only` seguem essa ordem.
- **Dois torrents com o mesmo nome de pasta e arquivos diferentes dividem a pasta.** A conferência é por arquivo.
- **Nos ajustes, Enter dentro de um campo não salva.**
- **Porta ocupada impede de abrir**, `--dir` que não existe dá "No such file or directory" e `SIGTERM` conta como queda. Os três estão em `docs/primeiras-tarefas.md`.
- **RUSTSEC-2026-0293 na `ringbuf`** está ignorado em `deny.toml`. Rever quando a `librqbit` atualizar, ou antes de ligar uTP.
- **Em 1024 x 768 o mapa da página ocupa 42% da dobra**, não mais da metade.
- **`docs/plano.md` cita `../programa`**, pasta que não existe para quem clona. Ficou porque o plano não é reescrito.

### Sem teste

- Diálogos do sistema, arrastar arquivos de verdade, área de transferência real e "Abrir pasta".
- Os critérios marcados "não refeito" em `docs/validacao.md`: o tempo de atualização da lista, as ações e o teclado na janela real e o custo do quadro com 10.000 linhas em `--release`.
- No Windows, o que só tem teste em Unix: links simbólicos, permissões e limite de arquivos abertos.
- Disco cheio, falta de energia de verdade, torrent com mais arquivos que o máximo do sistema.
- Memória com PEX ou DHT hostil e com muitos trackers hostis no mesmo `.torrent`.
- A janela no `appassert`, com escala de 100, 125 e 150%.
- A página em celular de verdade, com leitor de tela ouvido e aberta em navegador pelo endereço público.
