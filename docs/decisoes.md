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

Janela real do `eframe`, VoiceOver, disco cheio, tracker hostil, dezenas de torrents ao mesmo tempo, Windows e Linux.
