#!/bin/sh
# Refaz site/dados.js a partir de docs/evidencias/demo.jsonl, abre site/index.html no Chrome sem janela em
# 375, 768 e 1440 px, confere a página e grava as imagens em docs/evidencias/design/site-*.png.
# Uso: scripts/site-prints.sh (no Mac compartilhado, dentro de `vez tela 1`). Precisa do Node 22 ou mais novo.
# Outro caminho do navegador: CHROME=/caminho/do/chrome. Não usa porta: fala com o Chrome por um cano.
set -eu

cd "$(dirname "$0")/.."
CHROME=${CHROME:-"/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"}
[ -x "$CHROME" ] || { echo "site: navegador não encontrado em $CHROME" >&2; exit 1; }
export CHROME

perfil=$(mktemp -d /private/tmp/correnteza-XXXXXX)
trap 'rm -rf "$perfil"' EXIT
trap 'exit 1' INT TERM

PERFIL="$perfil" node --input-type=module - <<'JS'
import { spawn } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const retratos = readFileSync("docs/evidencias/demo.jsonl", "utf8").trim().split("\n").map((linha) => {
  const { estado, baixado, tamanho, descida, resta, canal } = JSON.parse(linha).torrents[0];
  return { estado, baixado, tamanho, descida, resta: resta && resta.secs, canal };
});
writeFileSync(
  "site/dados.js",
  "// Gerado por scripts/site-prints.sh a partir de docs/evidencias/demo.jsonl. Não editar à mão.\n" +
    `window.RETRATOS = ${JSON.stringify(retratos)};\n`,
);

const chrome = spawn(
  process.env.CHROME,
  [
    "--headless=new",
    "--remote-debugging-pipe",
    `--user-data-dir=${process.env.PERFIL}`,
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--use-mock-keychain",
    "--hide-scrollbars",
    "about:blank",
  ],
  { stdio: ["ignore", "ignore", "ignore", "pipe", "pipe"] },
);
const fechou = new Promise((resolver) => chrome.once("exit", resolver));

const pendentes = new Map();
const eventos = [];
let numero = 0;
let resto = "";
chrome.stdio[4].setEncoding("utf8");
chrome.stdio[4].on("data", (parte) => {
  const partes = (resto + parte).split("\0");
  resto = partes.pop();
  for (const mensagem of partes.map((texto) => JSON.parse(texto))) {
    if (mensagem.id) {
      pendentes.get(mensagem.id)(mensagem);
      pendentes.delete(mensagem.id);
    } else {
      eventos.push(mensagem);
    }
  }
});

let sessao;
function pedir(method, params = {}) {
  const id = ++numero;
  chrome.stdio[3].write(JSON.stringify({ id, method, params, sessionId: sessao }) + "\0");
  return new Promise((resolver, recusar) => {
    const prazo = setTimeout(() => recusar(new Error(`${method} não respondeu em 30 s`)), 30000);
    pendentes.set(id, ({ result, error }) => {
      clearTimeout(prazo);
      return error ? recusar(new Error(`${method}: ${error.message}`)) : resolver(result);
    });
  });
}

const dormir = (ms) => new Promise((resolver) => setTimeout(resolver, ms));

async function avaliar(expressao) {
  const { result, exceptionDetails } = await pedir("Runtime.evaluate", {
    expression: expressao,
    returnByValue: true,
    awaitPromise: true,
  });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  return result.value;
}

async function ate(expressao, oQue) {
  for (let vez = 0; vez < 200; vez += 1) {
    if (await avaliar(expressao)) return;
    await dormir(50);
  }
  throw new Error(`a página não chegou a: ${oQue}`);
}

const falhas = [];
const conferir = (certo, oQue) => certo || falhas.push(oQue);

// Roda dentro da página: rolagem, fontes, imagens, texto cortado e contraste AA.
const pagina = `(async () => {
  await document.fonts.ready;
  for (const imagem of document.images) imagem.loading = "eager";
  await Promise.all([...document.images].map((imagem) => imagem.decode().catch(() => {})));
  const ruins = [];
  const raiz = document.documentElement;
  if (raiz.scrollWidth > raiz.clientWidth) ruins.push("rolagem horizontal de " + (raiz.scrollWidth - raiz.clientWidth) + " px");
  for (const fonte of ["Bricolage Grotesque", "Instrument Sans"]) {
    if (![...document.fonts].some((face) => face.family.includes(fonte) && face.status === "loaded")) {
      ruins.push("fonte não carregou: " + fonte);
    }
  }
  for (const imagem of document.images) if (!imagem.naturalWidth) ruins.push("imagem quebrada: " + imagem.src);
  const numeros = (cor) => (cor.match(/[\\d.]+/g) ?? []).map(Number);
  const luz = (cor) => numeros(cor).slice(0, 3).map((v) => v / 255)
    .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4))
    .reduce((soma, v, i) => soma + v * [0.2126, 0.7152, 0.0722][i], 0);
  const fundoDe = (no) => {
    for (; no; no = no.parentElement) {
      const cor = getComputedStyle(no).backgroundColor;
      if (cor !== "rgba(0, 0, 0, 0)") return cor;
    }
    return getComputedStyle(document.body).backgroundColor;
  };
  for (const no of document.body.querySelectorAll("*")) {
    if (!no.checkVisibility() || no.matches(".pular, script")) continue;
    const nome = no.tagName.toLowerCase() + " \\"" + no.textContent.trim().slice(0, 30) + "\\"";
    const caixa = no.getBoundingClientRect();
    if (no.clientWidth && no.scrollWidth > no.clientWidth + 1) ruins.push("não cabe: " + nome);
    if (caixa.right > raiz.clientWidth + 1 || caixa.left < -1) ruins.push("sai da tela: " + nome);
    if (![...no.childNodes].some((filho) => filho.nodeType === 3 && filho.textContent.trim())) continue;
    const estilo = getComputedStyle(no);
    const [a, b] = [luz(estilo.color), luz(fundoDe(no))];
    const razao = (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
    const grande = parseFloat(estilo.fontSize) >= 24;
    if (!estilo.color.startsWith("rgb")) ruins.push("cor que não sei medir: " + estilo.color);
    else if (razao < (grande ? 3 : 4.5)) ruins.push("contraste " + razao.toFixed(2) + ": " + nome);
  }
  return ruins;
})()`;

const cheias = `[...document.querySelectorAll(".canal i")].filter((i) => i.offsetHeight > i.parentElement.clientHeight - 8).length`;

async function abrir(largura, altura, tema, { movimento = "no-preference", script = true } = {}) {
  await pedir("Emulation.setDeviceMetricsOverride", {
    width: largura,
    height: altura,
    deviceScaleFactor: 1,
    mobile: largura < 600,
  });
  await pedir("Emulation.setEmulatedMedia", {
    features: [
      { name: "prefers-color-scheme", value: tema },
      { name: "prefers-reduced-motion", value: movimento },
    ],
  });
  await pedir("Emulation.setScriptExecutionDisabled", { value: !script });
  await pedir("Page.navigate", { url: "about:blank" });
  await ate("location.href === 'about:blank'", "página em branco");
  await pedir("Page.navigate", { url: pathToFileURL("site/index.html").href });
  await ate("location.protocol === 'file:' && document.readyState === 'complete'", "carregar");
}

async function fotografar(nome, inteira = true) {
  const { cssContentSize } = await pedir("Page.getLayoutMetrics");
  const opcoes = inteira
    ? { captureBeyondViewport: true, clip: { x: 0, y: 0, scale: 1, width: cssContentSize.width, height: cssContentSize.height } }
    : {};
  const { data } = await pedir("Page.captureScreenshot", { format: "png", ...opcoes });
  writeFileSync(`docs/evidencias/design/site-${nome}.png`, Buffer.from(data, "base64"));
}

try {
  const { targetId } = await pedir("Target.createTarget", { url: "about:blank" });
  ({ sessionId: sessao } = await pedir("Target.attachToTarget", { targetId, flatten: true }));
  for (const dominio of ["Page", "Runtime", "Log"]) await pedir(`${dominio}.enable`);

  const temas = [["dark", "escuro"], ["light", "claro"]];
  for (const [largura, altura] of [[375, 812], [768, 1024], [1440, 900]]) {
    for (const [tema, nomeDoTema] of temas) {
      const cena = `${largura}-${nomeDoTema}`;
      await abrir(largura, altura, tema);
      conferir((await avaliar(cheias)) < 48, `${cena}: o canal não começou enchendo`);
      await ate("document.querySelector('[data-fim]') !== null", "o canal terminar de encher");
      await dormir(1000);
      conferir((await avaliar(cheias)) === 48, `${cena}: o canal não terminou cheio`);
      for (const ruim of await avaliar(pagina)) conferir(false, `${cena}: ${ruim}`);
      conferir(
        await avaliar("document.querySelector('.canal').getBoundingClientRect().bottom < innerHeight"),
        `${cena}: o canal não está na primeira dobra`,
      );
      conferir(
        await avaliar("document.querySelector('.janela video').getBoundingClientRect().top < innerHeight"),
        `${cena}: o vídeo não começa na primeira dobra`,
      );
      await fotografar(cena);
      if (largura === 1440) await fotografar(`${cena}-dobra`, false);
    }
  }

  // Sem movimento e sem JavaScript, o último retrato já vem pronto.
  for (const [nome, opcoes] of [["movimento-reduzido", { movimento: "reduce" }], ["sem-js", { script: false }]]) {
    await abrir(375, 812, "dark", opcoes);
    conferir((await avaliar(cheias)) === 48, `${nome}: o canal não está cheio`);
    conferir(await avaliar("document.querySelector('[data-fluxo] button').hidden"), `${nome}: "Repetir" à vista`);
    conferir(await avaliar("document.querySelector('[data-campo=estado]').textContent === 'semeando'"), `${nome}: estado`);
    await fotografar(`375-${nome}`);
  }

  // Teclado: o primeiro Tab chega no atalho para o conteúdo, e o foco aparece; "Repetir" refaz.
  await abrir(1440, 900, "dark");
  const tab = { key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 };
  await pedir("Input.dispatchKeyEvent", { type: "keyDown", ...tab });
  await pedir("Input.dispatchKeyEvent", { type: "keyUp", ...tab });
  conferir(await avaliar("document.activeElement.matches('.pular')"), "teclado: o primeiro Tab não é o atalho");
  conferir(await avaliar("getComputedStyle(document.activeElement).outlineStyle === 'solid'"), "teclado: foco sem contorno");
  await fotografar("1440-foco", false);
  await ate("document.querySelector('[data-fim]') !== null", "o canal terminar de encher");
  await avaliar("document.querySelector('[data-fluxo] button').click()");
  conferir((await avaliar(cheias)) < 48, '"Repetir" não refez o canal');
  await ate("document.querySelector('[data-campo=baixado]').textContent.startsWith('10,')", "o quadro do meio");
  await dormir(300);
  await fotografar("1440-enchendo", false);

  // O vídeo espera a pessoa mandar, e toca.
  conferir(await avaliar("document.querySelector('video').paused"), "o vídeo começou sozinho");
  await avaliar("document.querySelector('video').play()");
  await ate("document.querySelector('video').currentTime > 0.5", "o vídeo andar");
  conferir(await avaliar("document.querySelector('video').videoWidth === 1280"), "o vídeo não tem 1280 px");

  for (const { method, params } of eventos) {
    if (method === "Runtime.exceptionThrown") conferir(false, `erro na página: ${params.exceptionDetails.text}`);
    if (method === "Log.entryAdded" && params.entry.level === "error") conferir(false, `console: ${params.entry.text}`);
  }
} finally {
  // Encerra só o navegador que este script abriu, pelo PID, e espera ele sair antes de apagar o perfil.
  chrome.kill();
  const parado = setTimeout(() => chrome.kill("SIGKILL"), 5000);
  await fechou;
  clearTimeout(parado);
}

if (falhas.length) {
  console.error(falhas.join("\n"));
  process.exit(1);
}
console.log("site: 375, 768 e 1440 px conferidos nos dois temas, sem movimento, sem JavaScript e pelo teclado");
JS
