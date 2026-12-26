# Como contribuir

Toda ajuda serve: um torrent que se comportou mal, o que aconteceu no Windows ou no Linux, uma correção. Para escolher o que fazer, veja [docs/primeiras-tarefas.md](docs/primeiras-tarefas.md).

## Antes de abrir um PR

```sh
cargo fmt --check
cargo clippy --workspace --locked -- -D warnings
cargo test --workspace --locked
python3 scripts/licenses.py --confere
```

Quem muda a tela regrava as imagens com `UPDATE_SNAPSHOTS=1 cargo test -p seedpace-ui --test snapshots` (só no macOS) e olha cada uma. `scripts/smoke.sh` e `scripts/evidence.sh` abrem a janela real; o segundo regrava as imagens dela em `docs/evidencias/design` e, com `--video`, o vídeo da página. Quem muda a página confere o teste nos três navegadores: o workflow `Page` roda a cada envio e guarda as fotos no artefato `page-results`. Para rodar na sua máquina: `cd qa && npm ci && npx playwright install && npx playwright test`.

## Regras

- O domínio (`crates/core`) não faz rede, disco nem relógio. As camadas estão em [docs/arquitetura.md](docs/arquitetura.md).
- Teste usa só `127.0.0.1`, portas 4250 a 4259, com arquivos gerados na hora, DHT, LSD e UPnP desligados. Exemplo, print e vídeo só com nomes de conteúdo livre.
- Teste que mexe em arquivo da pessoa confere o conteúdo por SHA-256, não só se existe.
- Dependência nova só com motivo em `docs/decisoes.md`, versão travada com `=`, e `python3 scripts/licenses.py` rodado depois.
- Commits de uma linha, `tipo: descrição curta` (`feat`, `fix`, `test`, `docs`, `chore`).

Ao contribuir você concorda em licenciar o que enviou sob a [Apache-2.0](LICENSE) e em seguir o [código de conduta](CODE_OF_CONDUCT.md).
