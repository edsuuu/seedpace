// A página de site/ em seis larguras, nos dois temas, com e sem movimento, nos três navegadores.
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

const TAMANHOS = [[320, 640], [375, 812], [768, 1024], [1024, 768], [1440, 900], [1920, 1080]];

// Os arquivos saem direto do disco: sem servidor, sem porta e sem rede.
test.beforeEach(async ({ context }) => {
  // Só http: os ícones do vídeo no WebKit são endereços blob: do navegador.
  await context.route(/^https?:/, (rota) => {
    const { hostname, pathname } = new URL(rota.request().url());
    if (hostname !== "correnteza.test") return rota.abort();
    return rota.fulfill({ path: fileURLToPath(new URL(`../site${pathname}`, import.meta.url)) });
  });
});

/** Roda dentro da página e devolve o que está errado: rolagem, corte, sobreposição, alvo, imagem, fonte e contraste. */
async function examinar() {
  await document.fonts.ready;
  for (const imagem of document.images) imagem.loading = "eager";
  await Promise.all([...document.images].map((imagem) => imagem.decode().catch(() => {})));

  const ruins = [];
  const raiz = document.documentElement;
  const nomeDe = (no) => `${no.tagName.toLowerCase()} "${no.textContent.trim().slice(0, 30)}"`;
  if (raiz.scrollWidth > raiz.clientWidth) ruins.push(`rolagem lateral de ${raiz.scrollWidth - raiz.clientWidth} px`);
  for (const imagem of document.images) if (!imagem.naturalWidth) ruins.push(`imagem quebrada: ${imagem.src}`);
  for (const fonte of ["Bricolage Grotesque", "Instrument Sans"]) {
    const carregou = [...document.fonts].some((face) => face.family.includes(fonte) && face.status === "loaded");
    if (!carregou) ruins.push(`fonte não carregou: ${fonte}`);
  }

  const luz = (cor) => cor.match(/[\d.]+/g).slice(0, 3).map((valor) => valor / 255)
    .map((valor) => (valor <= 0.04045 ? valor / 12.92 : ((valor + 0.055) / 1.055) ** 2.4))
    .reduce((soma, valor, i) => soma + valor * [0.2126, 0.7152, 0.0722][i], 0);
  const fundoDe = (no) => {
    for (; no; no = no.parentElement) {
      const cor = getComputedStyle(no).backgroundColor;
      if (cor !== "rgba(0, 0, 0, 0)" && cor !== "transparent") return cor;
    }
    return getComputedStyle(document.body).backgroundColor;
  };

  const textos = [];
  for (const no of document.body.querySelectorAll("*")) {
    if (!no.checkVisibility() || no.matches(".pular, script")) continue;
    const caixa = no.getBoundingClientRect();
    if (no.clientWidth && no.scrollWidth > no.clientWidth + 1) ruins.push(`não cabe: ${nomeDe(no)}`);
    if (caixa.right > raiz.clientWidth + 1 || caixa.left < -1) ruins.push(`sai da tela: ${nomeDe(no)}`);
    if (no.matches("a, button") && Math.min(caixa.width, caixa.height) < 24) {
      ruins.push(`alvo de ${caixa.width.toFixed(1)} x ${caixa.height.toFixed(1)} px: ${nomeDe(no)}`);
    }

    const pedacos = [...no.childNodes].filter((filho) => filho.nodeType === Node.TEXT_NODE && filho.textContent.trim());
    if (pedacos.length === 0) continue;
    for (const pedaco of pedacos) {
      const trecho = document.createRange();
      trecho.selectNodeContents(pedaco);
      for (const linha of trecho.getClientRects()) textos.push({ no, linha });
    }
    const estilo = getComputedStyle(no);
    const [frente, fundo] = [luz(estilo.color), luz(fundoDe(no))];
    const razao = (Math.max(frente, fundo) + 0.05) / (Math.min(frente, fundo) + 0.05);
    const minimo = parseFloat(estilo.fontSize) >= 24 ? 3 : 4.5;
    if (razao < minimo) ruins.push(`contraste ${razao.toFixed(2)}: ${nomeDe(no)}`);
  }

  // Metade da altura da menor linha: a caixa do texto é mais alta que a letra e encosta na vizinha sem cobri-la.
  textos.forEach((um, i) => {
    for (const outro of textos.slice(i + 1)) {
      if (um.no === outro.no) continue;
      const largura = Math.min(um.linha.right, outro.linha.right) - Math.max(um.linha.left, outro.linha.left);
      const altura = Math.min(um.linha.bottom, outro.linha.bottom) - Math.max(um.linha.top, outro.linha.top);
      if (largura > 2 && altura > Math.min(um.linha.height, outro.linha.height) / 2) {
        ruins.push(`sobrepostos: ${nomeDe(um.no)} e ${nomeDe(outro.no)}`);
      }
    }
  });
  return ruins;
}

function vigiar(page) {
  const erros = [];
  page.on("pageerror", (erro) => erros.push(erro.message));
  page.on("console", (mensagem) => mensagem.type() === "error" && erros.push(mensagem.text()));
  page.on("response", (resposta) => resposta.status() >= 400 && erros.push(`${resposta.status()} ${resposta.url()}`));
  return erros;
}

for (const [width, height] of TAMANHOS) {
  for (const colorScheme of ["dark", "light"]) {
    for (const reducedMotion of ["no-preference", "reduce"]) {
      test(`${width} px, ${colorScheme}, movimento ${reducedMotion}`, async ({ page }) => {
        const erros = vigiar(page);
        await page.setViewportSize({ width, height });
        await page.emulateMedia({ colorScheme, reducedMotion });
        await page.goto("/index.html");
        if (reducedMotion === "reduce") {
          await expect(page.getByRole("button", { name: "Repetir" })).toBeHidden();
        } else {
          await expect(page.locator("[data-fim]")).toBeVisible({ timeout: 20_000 });
        }
        await expect(page.locator("[data-campo=estado]")).toHaveText("semeando");
        expect(await page.evaluate(examinar)).toEqual([]);
        expect(erros).toEqual([]);
      });
    }
  }
}

for (const [width, height] of [[375, 812], [768, 1024], [1440, 900]]) {
  test(`canal e vídeo na primeira dobra, ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.goto("/index.html");
    const canal = await page.locator(".canal").boundingBox();
    expect(canal.y + canal.height).toBeLessThan(height);

    const video = page.locator("video");
    await expect(video).toBeVisible();
    expect((await video.boundingBox()).y).toBeLessThan(height);
    // Só toca se a pessoa mandar.
    const { autoplay, controls, muted, paused, preload, poster, src } = await video.evaluate((no) => ({
      autoplay: no.autoplay, controls: no.controls, muted: no.muted, paused: no.paused, preload: no.preload, poster: no.poster, src: no.src,
    }));
    expect({ autoplay, controls, muted, paused, preload }).toEqual({ autoplay: false, controls: true, muted: true, paused: true, preload: "none" });
    const tipo = (url) => page.evaluate(async (endereco) => (await fetch(endereco)).headers.get("content-type"), url);
    expect(await tipo(poster)).toBe("image/png");
    expect(await tipo(src)).toBe("video/mp4");
    // Quem não vê o vídeo lê o que acontece nele.
    await expect(video).toHaveAccessibleName(/três torrents/);
    await expect(video).toHaveAccessibleDescription(/pausado no meio/);
  });
}

test.describe("sem JavaScript", () => {
  test.use({ javaScriptEnabled: false, viewport: { width: 375, height: 812 } });

  test("o canal já vem cheio e tudo se lê", async ({ page }) => {
    await page.goto("/index.html");
    await expect(page.locator("[data-campo=baixado]")).toHaveText("12,0 de 12,0 MiB");
    await expect(page.getByRole("button", { name: "Repetir" })).toBeHidden();
    await expect(page.locator("video")).toBeVisible();
    await expect(page.getByRole("heading", { name: "Compilar e usar" })).toBeVisible();
  });
});

test("Tab chega a todo controle, com o foco à vista", async ({ page, browserName }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto("/index.html");
  await expect(page.getByRole("button", { name: "Repetir" })).toBeVisible();
  // No Safari do macOS, o Tab sozinho pula os links.
  const tecla = browserName === "webkit" && process.platform === "darwin" ? "Alt+Tab" : "Tab";
  const total = await page.evaluate(() => {
    window.vistos = new Set();
    window.semContorno = [];
    return document.querySelectorAll("a, button, video").length;
  });
  for (let vez = 0; vez < 60; vez += 1) {
    await page.keyboard.press(tecla);
    const chegou = await page.evaluate(() => {
      const no = document.activeElement;
      if (no.matches("a, button, video")) window.vistos.add(no);
      // O vídeo mostra o foco nos controles dele, que são do navegador.
      if (no.matches("a, button") && getComputedStyle(no).outlineStyle !== "solid") window.semContorno.push(no.textContent);
      return window.vistos.size;
    });
    if (vez === 0) await expect(page.locator(".pular")).toBeFocused();
    if (chegou === total) break;
  }
  expect(await page.evaluate(() => window.vistos.size)).toBe(total);
  expect(await page.evaluate(() => window.semContorno)).toEqual([]);
});
