# Correnteza: objetivo

> Escrito em 23/12/2026, com os nomes da época. O projeto hoje se chama Seedpace; a tabela de nomes antigos e novos está no alto de [plano.md](plano.md).

Cliente de torrent para desktop, todo em Rust, no lugar do qBittorrent. Nome provisório até a publicação.

## Para quem

Quem baixa e semeia torrents no computador e quer um app que abre rápido, mostra com clareza o que cada torrent está fazendo e não esconde nada atrás de dezenas de ajustes. Também quem prefere o terminal: o mesmo motor roda sem janela.

## O que a pessoa consegue na v1

1. Abrir um ou vários `.torrent` (diálogo, arrastar para a janela ou argumento) e colar um magnet.
2. Ver, antes de começar, o nome, o tamanho, os arquivos e a pasta final; escolher a pasta e quais arquivos baixar. Se já houver arquivo com o mesmo nome no destino, o app avisa e só segue com confirmação.
3. Acompanhar a lista: nome, tamanho, progresso, estado, velocidade de descida e de subida, tempo restante e ratio.
4. Entender o estado de cada um: baixando, semeando, parado, na fila, verificando, com erro, buscando metadados e concluído.
5. Pausar, retomar, remover (com ou sem os arquivos, sem tocar em arquivo que não é do torrent), mudar os arquivos escolhidos e verificar de novo.
6. Controlar a fila (quantos baixam ao mesmo tempo e em que ordem), os limites globais de velocidade e até que ratio semear.
7. Fechar o app, ou perder a energia, e continuar de onde parou. Depois de queda, o app confere os arquivos por inteiro antes de continuar.
8. Fazer o mesmo pela linha de comando `correnteza`, sobre o mesmo motor.

## O que o motor já entrega de graça (librqbit 9.1.0, medido em `docs/prototipos/`)

Entra na v1 sem código nosso além da ligação:

- `.torrent` e magnet (metadados buscados nos pares), trackers HTTP e UDP, DHT, PEX, descoberta local (LSD), IPv6, torrents privados.
- Listar arquivos sem iniciar, escolher arquivos e trocar a escolha depois.
- Pausar e retomar, esquecer um torrent.
- Limite global de descida e de subida, trocado com o motor rodando.
- Por torrent: estado, bytes baixados e enviados, progresso por arquivo, velocidade, tempo restante e mapa de pedaços.
- Estado gravado em disco e retomada sem conferir tudo de novo (fastresume) depois de fechamento normal.
- Conferência dos arquivos que já estão na pasta (semeia o que a pessoa já tem, com a confirmação dela).
- UPnP, uTP, proxy SOCKS5 e criação de `.torrent`: o motor tem; na v1 entram UPnP (desligado por padrão) e criação pelo CLI.
- Recusa de `.torrent` com `..` ou separador no nome de arquivo e teto de 32 MiB nos metadados vindos da rede.

O que o motor não tem, ou faz de um jeito que perde dado, e nós escrevemos por cima:

- Fila, parada por ratio, estado "na fila" e "buscando metadados", trava de instância única e os ajustes.
- Enviado acumulado: o contador do motor zera a cada pausa.
- Pasta própria de cada torrent e conferência do destino: o motor solta os arquivos na pasta escolhida e, mandado sobrescrever, corta arquivo alheio de mesmo nome.
- Apagar só o que é do torrent: o apagar do motor leva junto o que já existia.
- Cópia do `.torrent`: o motor apaga a dele ao esquecer o torrent.
- Conferência completa depois de queda: o motor grava com `sync` o mapa de pedaços, não os dados.
- Teto na resposta do tracker HTTP: cópia corrigida de `librqbit-tracker-comms`.
- Validação de caminho com as regras de cada sistema.

## Critérios de aceite

Cada item é conferido por comando ou por evidência registrada em `docs/validacao.md`. Rede: só `127.0.0.1`, com tracker e semeador próprios, arquivos gerados na hora, DHT, UPnP e LSD desligados.

1. **Compila e testa.** `cargo build --workspace --locked` e `cargo test --workspace --locked` passam no macOS ARM64. O fluxo de CI compila e testa em macOS, Linux e Windows e guarda `correnteza.exe` e `correnteza-app.exe` como artefatos.
2. **Baixar por `.torrent`.** `correnteza baixar` contra um semeador local conclui e o SHA-256 de cada arquivo é igual ao da origem.
3. **Magnet.** Com um magnet que aponta o tracker local, o torrent aparece como "buscando metadados", depois baixa e confere. Cancelar durante a busca remove o item sem deixar arquivo. Fechar e reabrir durante a busca mantém o item; se os metadados chegam sem diálogo aberto, ele fica "parado" com a ação "Escolher pasta e arquivos". No CLI, a pasta e os arquivos dados em `baixar` valem quando os metadados chegam, mesmo depois de reabrir.
4. **Pasta e arquivos.** A prévia lista nomes, tamanhos e a pasta final antes de qualquer escrita; torrent de vários arquivos vai para `<pasta>/<nome do torrent>`. Com 2 de 3 arquivos escolhidos, o total mostrado é o dos escolhidos, os 2 conferem por SHA-256 e o terceiro não é baixado (no máximo os pedaços que ele divide com um vizinho). Marcar o terceiro depois faz o torrent baixá-lo. Com um arquivo alheio de mesmo nome no destino, adicionar é recusado sem a confirmação e o SHA-256 do arquivo alheio continua igual. Arquivo alheio maior que o do torrent e destino que já é de outro torrent da lista são recusados sempre.
5. **Lista.** Cada linha mostra nome, tamanho, progresso, estado, descida, subida, tempo restante e ratio, e muda em até 1 s depois que o motor muda.
6. **Estados.** Um teste leva um torrent por cada um dos 8 estados e confere o texto mostrado: baixando, semeando, parado, na fila, verificando, com erro, buscando metadados, concluído. Pausar durante a conferência mostra "parado", não "verificando".
7. **Fila.** Com máximo de 2 downloads e 4 torrents, 2 ficam "baixando" e 2 "na fila"; quando um conclui, o próximo da ordem começa; mover um item para o topo muda quem entra. Pausado pela pessoa nunca é iniciado pela fila.
8. **Limites.** Com limite global de 1 MiB/s, a média medida em 10 s fica em até 1,2 MiB/s, na descida e na subida. Tirar o limite com o download rodando faz a velocidade subir sem reiniciar.
9. **Semeadura.** Torrent concluído passa a "semeando" e outro cliente local baixa dele. Pausar e retomar duas vezes não diminui o enviado. Com alvo de ratio 1,0, para ao atingir e continua "concluído" depois de 10 ciclos do laço. O ratio acumulado é o mesmo antes e depois de reabrir o app.
10. **Retomada.** Com o processo morto por `kill -9` no meio do download, reabrir mostra "verificando", depois progresso maior que zero, conclui e o SHA-256 confere. Com fechamento sujo e um trecho já baixado zerado no disco, os pedaços estragados são baixados de novo e o SHA-256 confere. Fechar normalmente retoma sem conferir tudo.
11. **Ações.** Pausar, retomar, remover sem apagar e remover apagando funcionam pela janela e pelo CLI. Remover apagando só apaga arquivos do torrent, dentro da pasta dele: um arquivo que já existia ali e não foi escolhido continua com o mesmo SHA-256. Ação que falha aparece: `correnteza pausar` com id que não existe sai com 1, e arquivo que não deu para apagar é listado no erro. "Verificar de novo" com a pasta de destino indisponível deixa o item "com erro", e "Tentar de novo" o recupera quando a pasta volta.
12. **Importar.** Três `.torrent` escolhidos de uma vez no diálogo, soltos na janela ou passados como argumento entram na lista; `.torrent` repetido não duplica.
13. **Caminho seguro.** Em todos os sistemas, `.torrent` com `..`, caminho absoluto, separador dentro do nome, caractere de controle ou link simbólico que aponta para fora é recusado antes de qualquer escrita, e o teste confere que nada foi criado fora da pasta escolhida. As regras do Windows (`:`, que cobre `C:`, nome reservado, ponto ou espaço no fim) valem só no Windows e são testadas aqui por parâmetro. No macOS e no Linux, um torrent com pasta `E.T.` ou arquivo com `:` no nome é aceito e baixa.
14. **Leitura limitada.** `.torrent` maior que 32 MiB é recusado sem ser carregado inteiro. Tracker HTTP que devolve 256 MiB, ou que nunca termina, é cortado em 1 MiB ou 30 s; durante o ataque a memória do processo (RSS) cresce menos de 64 MiB e o torrent conclui pelo tracker bom.
15. **Teclado.** Tudo que a janela faz é feito sem mouse: navegar e selecionar na lista, abrir, colar magnet, pausar, retomar, remover, filtrar, abrir ajustes e fechar diálogos. Foco sempre visível. A lista de atalhos está no README.
16. **Leitor de tela.** Na árvore de acessibilidade, cada linha visível tem papel de linha, nome composto (nome, estado, progresso, velocidade, tempo) e marca de seleção; todo botão, campo e caixa de marcar tem nome. Conferido por teste. A conferência com o VoiceOver real fica registrada como testada ou "não testada".
17. **Lista longa.** Com 10.000 torrents, o custo médio de um quadro (lógica e layout) fica abaixo de 4 ms e setas, Home, End e PageUp/PageDown levam a seleção à vista.
18. **Tema.** Escuro (turquesa sobre grafite frio) e claro neutro. Um teste calcula o contraste de cada par texto/fundo dos tokens e exige 4,5:1 para texto e 3:1 para borda de controle e foco. Janela em 960x600, 1280x800 e 1600x1000 sem corte, sobreposição ou rolagem horizontal, com imagens em `docs/evidencias/design/`.
19. **Telas completas.** Vazio, buscando metadados, erro, concluído, nome longo e muitos dados têm imagem em `docs/evidencias/design/`, nos dois temas.
20. **Uma instância.** Abrir o app ou o CLI com a mesma pasta de estado já em uso é recusado com mensagem clara e o estado fica intacto.
21. **Limpeza.** Depois dos testes e de fechar o app não sobra processo nem porta do projeto: `pgrep -fl "target/(debug|release)/(correnteza|examples/demo)"` e `lsof -nP -iTCP:4250-4259 -sTCP:LISTEN` voltam vazios.
22. **Sem dados pessoais.** `git grep -nIE "/Users/[a-z]|/home/[a-z]"` não acha nada; prints e vídeo só mostram nomes de conteúdo livre.
23. **README.** Uma pessoa nova segue o README e baixa, pela janela e pelo CLI, o exemplo servido por `cargo run -p correnteza-motor --example demo`, sem tocar rede pública.
24. **Página.** `site/` abre sem build; a primeira dobra mostra o mapa de pedaços enchendo e a lista viva, com print e vídeo gravados do app real; legível em 375, 768 e 1440 px, sem JavaScript e com `prefers-reduced-motion`.
25. **Repositório.** Apache-2.0, `NOTICE`, licenças de terceiros, guia de contribuição, código de conduta, política de segurança, modelos de issue e PR, CI e `docs/primeiras-tarefas.md`.

## Fora da v1

- RSS, busca por plugins, interface web e I2P.
- Limite por torrent, limite alternativo com agendamento, parada por tempo de semeadura.
- Categorias, etiquetas, filtro por tracker, prioridade por arquivo (só marcar ou desmarcar).
- Criptografia do protocolo (MSE) e torrents só v2: o motor não tem. Download em ordem que não a sequencial também não.
- Mover os dados de um torrent para outra pasta, pasta temporária para incompletos, extensão em arquivo incompleto.
- Proxy, filtro de IP, escolha de interface de rede. Sem proxy com senha, a v1 não guarda segredo nenhum; quando entrar, a senha vai para o chaveiro do sistema.
- Abrir `.torrent` por URL `http(s)`: o motor lê a resposta sem teto.
- Lista de pares e de trackers em tela própria (a v1 mostra só as contagens), edição de trackers, superseeding.
- Controlar pelo CLI um app que já está aberto, ícone na bandeja, avisos do sistema, iniciar com o sistema, registrar o app como destino de `.torrent` e de magnet.
- Fila que pula sozinha o torrent sem pares: na v1 ele ocupa a vaga e a tela mostra "sem pares".
- Instalador e assinatura para macOS e Windows: dependem de contas e certificados do dono.
- Interface em outros idiomas.

## Franqueza

- **Windows:** só vale o que o CI provar. A janela no Windows fica "não testada" até alguém abrir.
- **Rede pública:** nenhum teste baixa de tracker ou DHT público. O primeiro download de verdade depende do dono.
- **VoiceOver:** a árvore de acessibilidade é testada; ouvir o leitor de tela na janela real depende de permissão no Mac do dono.
- **Rapidez:** o que se afirma é o que for medido (tempo de abrir, custo do quadro, velocidade em loopback), com os números em `docs/validacao.md`. Não há comparação com o qBittorrent sem medir os dois.
- **Depois de queda:** processo morto ou energia perdida faz o app conferir todos os torrents por inteiro ao reabrir. É o preço de não mostrar "concluído" com arquivo estragado; em torrents grandes leva minutos.
- **Fila:** torrent sem pares no topo segura a vaga até a pessoa mover ou pausar.
- **Tracker:** o teto na resposta vem de uma cópia local de uma crate da librqbit, com a correção ainda não enviada ao upstream.
