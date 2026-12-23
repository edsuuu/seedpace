# Fontes e ícones

Tudo aqui é embutido no binário da janela. O egui só lê TTF e OTF.

| Arquivo | Origem e versão | Licença | Como foi feito |
|---|---|---|---|
| `fontes/BricolageGrotesque.ttf`, `-ext.ttf` | npm `@fontsource-variable/bricolage-grotesque` 5.3.2, recortes `latin` e `latin-ext`, eixo `wght` | OFL-1.1, `OFL-bricolage-grotesque.txt` | `fontes/converter.swift` (WOFF2 para TTF, tabelas sem alteração) |
| `fontes/InstrumentSans.ttf`, `-ext.ttf` | npm `@fontsource-variable/instrument-sans` 5.3.1, recortes `latin` e `latin-ext`, eixo `wght` | OFL-1.1, `OFL-instrument-sans.txt` | `fontes/converter.swift` |
| `fontes/JetBrainsMono-Regular.ttf`, `-Medium.ttf` | JetBrains Mono NL 2.304, da distribuição Nerd Fonts 3.5.1 | OFL-1.1, `OFL-jetbrains-mono.txt` | `hb-subset`: só latim e os sinais usados em números; os ícones da Nerd Fonts ficaram de fora |
| `icones/Phosphor.ttf` | Phosphor Icons 2.1, regular, da crate `egui-phosphor` 0.15.0 | MIT, `LICENSE-phosphor.txt` | cópia sem alteração |

Fora desses recortes (cirílico, grego), o texto cai nas fontes padrão do egui.

## Refazer

```sh
swift converter.swift bricolage-grotesque-latin-wght-normal.woff2 BricolageGrotesque.ttf
hb-subset --unicodes="0020-007E,00A0-017F,2010-2026,2032,2033,20AC,2122,2190-2193,2212,221E,2248,2260,2264,2265" \
  --layout-features="" --output-file=JetBrainsMono-Regular.ttf JetBrainsMonoNLNerdFontMono-Regular.ttf
```

## SHA-256

```
9f99dc572073b6d2758f24a1af10ceb951bfd27c432dd64d762a698a39c059b0  fontes/BricolageGrotesque-ext.ttf
bf7e04a8decb57e19d0d53173d29d386d23d2e957b8a3acc66d8cdd26d0bf24b  fontes/BricolageGrotesque.ttf
45e8d016e4bcd71a88d7522edec5fdef584e54bc250f182bf8d77ab8bf7e75aa  fontes/InstrumentSans-ext.ttf
20a805124288990b460cb9632c055f3d850fa27ecdb3824b4c6ff7233a147b9b  fontes/InstrumentSans.ttf
400b4d4fefcd9f4923bedb740b0ad50f7a7e2833692a91235f9c81c26b7bef8d  fontes/JetBrainsMono-Medium.ttf
d650cbd3dc73c3f60d357a14a9523cac92fb6c91abbed9cede8f213c55d853b2  fontes/JetBrainsMono-Regular.ttf
06b91e022b7ee899a63efced879392a74f0bacbda54e4467e9f663220d173a10  icones/Phosphor.ttf
```

Origem das conversões:

```
183c5d98c55eca732194a0ed8ffa9c41621d573e6ffc95a0117953c9f981ced4  bricolage-grotesque-latin-wght-normal.woff2
a64346ad14f795677589223b8f6466545391cd257cb2f054fc87c08eafe01b3b  bricolage-grotesque-latin-ext-wght-normal.woff2
2ee17598a98d8a59e4df8152d015bec9ab8e4d5672cc0ab42bef806b568e3971  instrument-sans-latin-wght-normal.woff2
c4fcfea41f2c1cfeea9211fa43679845454a1d0e0d7e95e069c7e73c4ae302d2  instrument-sans-latin-ext-wght-normal.woff2
```
