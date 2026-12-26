// A página de site/ em seis larguras, nos dois temas, com e sem movimento, nos três navegadores.
import { fileURLToPath } from "node:url";
import { expect, test } from "@playwright/test";

const SIZES = [[320, 640], [375, 812], [768, 1024], [1024, 768], [1440, 900], [1920, 1080]];
const ROWS = ["o-que-e-o-seedpace", "cada-estado-da-lista", "escolher-pasta-e-arqs", "compilar-e-usar"];
const FULL = /768 de 768.*100%/;

// Os arquivos saem direto do disco: sem servidor, sem porta e sem rede.
test.beforeEach(async ({ context }) => {
  // Só http: os ícones do vídeo no WebKit são endereços blob: do navegador.
  await context.route(/^https?:/, (route) => {
    const { hostname, pathname } = new URL(route.request().url());
    if (hostname !== "seedpace.test") return route.abort();
    // O design system mora em docs/ e usa o CSS e o JavaScript de site/.
    const file = /^\/(docs|site)\//.test(pathname) ? `..${pathname}` : `../site${pathname}`;
    return route.fulfill({ path: fileURLToPath(new URL(file, import.meta.url)) });
  });
});

/** Roda dentro da página e devolve o que está errado: rolagem, corte, sobreposição, alvo, letra, imagem, fonte e contraste. */
async function inspect() {
  await document.fonts.ready;
  for (const image of document.images) image.loading = "eager";
  await Promise.all([...document.images].map((image) => image.decode().catch(() => {})));

  const problems = [];
  const root = document.documentElement;
  const nameOf = (node) => `${node.tagName.toLowerCase()} "${node.textContent.trim().slice(0, 30)}"`;
  if (root.scrollWidth > root.clientWidth) problems.push(`sideways scroll of ${root.scrollWidth - root.clientWidth} px`);
  for (const image of document.images) if (image.checkVisibility() && !image.naturalWidth) problems.push(`broken image: ${image.src}`);
  const loaded = [...document.fonts].some((face) => face.family.includes("Schibsted Grotesk") && face.status === "loaded");
  if (!loaded) problems.push("font not loaded");

  const light = (color) => color.match(/[\d.]+/g).slice(0, 3).map((value) => value / 255)
    .map((value) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4))
    .reduce((sum, value, index) => sum + value * [0.2126, 0.7152, 0.0722][index], 0);
  const backgroundOf = (node) => {
    for (; node; node = node.parentElement) {
      const color = getComputedStyle(node).backgroundColor;
      if (color !== "rgba(0, 0, 0, 0)" && color !== "transparent") return color;
    }
    return getComputedStyle(document.body).backgroundColor;
  };

  // Com mouse, a linha da lista tem 28 px, como na janela. No celular, 44.
  const rowHeight = innerWidth < 768 ? 44 : 28;
  const lines = [];
  for (const node of document.body.querySelectorAll("*")) {
    if (!node.checkVisibility() || node.matches(".skip, script")) continue;
    const box = node.getBoundingClientRect();
    if (node.clientWidth && node.scrollWidth > node.clientWidth + 1) problems.push(`does not fit: ${nameOf(node)}`);
    if (box.right > root.clientWidth + 1 || box.left < -1) problems.push(`off screen: ${nameOf(node)}`);
    const smallest = node.matches("summary") ? rowHeight : 44;
    if (node.matches("a, button, summary") && Math.min(box.width, box.height) < smallest - 0.5) {
      problems.push(`target of ${box.width.toFixed(1)} x ${box.height.toFixed(1)} px: ${nameOf(node)}`);
    }

    const texts = [...node.childNodes].filter((child) => child.nodeType === Node.TEXT_NODE && child.textContent.trim());
    if (texts.length === 0) continue;
    for (const text of texts) {
      const range = document.createRange();
      range.selectNodeContents(text);
      for (const line of range.getClientRects()) lines.push({ node, line });
    }
    const style = getComputedStyle(node);
    if (parseFloat(style.fontSize) < 16) problems.push(`text of ${style.fontSize}: ${nameOf(node)}`);
    const [front, back] = [light(style.color), light(backgroundOf(node))];
    const ratio = (Math.max(front, back) + 0.05) / (Math.min(front, back) + 0.05);
    if (ratio < 4.5) problems.push(`contrast ${ratio.toFixed(2)}: ${nameOf(node)}`);
  }

  // Metade da altura da menor linha: a caixa do texto é mais alta que a letra e encosta na vizinha sem cobri-la.
  lines.forEach((one, index) => {
    for (const other of lines.slice(index + 1)) {
      if (one.node === other.node) continue;
      const width = Math.min(one.line.right, other.line.right) - Math.max(one.line.left, other.line.left);
      const height = Math.min(one.line.bottom, other.line.bottom) - Math.max(one.line.top, other.line.top);
      if (width > 2 && height > Math.min(one.line.height, other.line.height) / 2) {
        problems.push(`overlap: ${nameOf(one.node)} and ${nameOf(other.node)}`);
      }
    }
  });
  return problems;
}

function watch(page) {
  const errors = [];
  page.on("pageerror", (error) => errors.push(error.message));
  page.on("console", (message) => message.type() === "error" && errors.push(message.text()));
  page.on("response", (response) => response.status() >= 400 && errors.push(`${response.status()} ${response.url()}`));
  return errors;
}

const shoot = (page, name, fullPage = false) => page.screenshot({ path: test.info().outputPath(`${name}.png`), fullPage });
const rowOf = (page, name) => page.locator(`#${name} > summary`);
const scrollTo = (page, share) => page.evaluate((part) => {
  window.scrollTo(0, part * (document.documentElement.scrollHeight - innerHeight));
}, share);

for (const [width, height] of SIZES) {
  for (const colorScheme of ["dark", "light"]) {
    for (const reducedMotion of ["no-preference", "reduce"]) {
      test(`${width} px, ${colorScheme}, motion ${reducedMotion}`, async ({ page }) => {
        const errors = watch(page);
        await page.setViewportSize({ width, height });
        await page.emulateMedia({ colorScheme, reducedMotion });
        await page.goto("/index.html");
        const counter = page.locator(".counter");
        await expect(counter).toHaveText(reducedMotion === "reduce" ? /semeando\s+768 de 768.*100%/ : /baixando\s+312 de 768.*40%/);
        await page.evaluate(() => document.fonts.ready);
        await shoot(page, "fold");

        await expect(page.locator(".map > i")).toHaveCount(768);
        const map = await page.locator(".map").boundingBox();
        // 1024 x 768 fica de fora: 768 pedaços quadrados só cabem ali em 48 x 16.
        if (width !== 1024) expect(map.height).toBeGreaterThan(height / 2);
        const [first, second] = await page.locator(".map > i").evaluateAll((all) => all.slice(0, 2).map((one) => one.getBoundingClientRect().toJSON()));
        expect(Math.abs(first.width - first.height)).toBeLessThan(0.5);
        expect(second.left - first.right).toBeCloseTo(1, 0);
        // As quatro linhas cabem na dobra, menos nas telas em pé mais baixas, onde o mapa quase a toma toda.
        if (width !== 320) {
          const last = await rowOf(page, ROWS[3]).boundingBox();
          expect(last.y + last.height).toBeLessThanOrEqual(height);
        }
        expect(await page.evaluate(inspect)).toEqual([]);

        for (const name of ROWS.slice(0, 3)) await rowOf(page, name).click();
        for (const name of ROWS) await expect(page.locator(`#${name} h2`).first()).toBeVisible();
        await scrollTo(page, 0);
        expect(await page.evaluate(inspect)).toEqual([]);
        // Os cliques rolam a página: a foto espera os últimos pedaços acenderem.
        await page.waitForTimeout(800);
        await shoot(page, "open", true);
        expect(errors).toEqual([]);
      });
    }
  }
}

for (const [width, height] of SIZES) {
  test(`the map stays pinned and fills while scrolling, ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.goto("/index.html");
    const count = async () => Number(await page.locator("[data-count]").textContent());
    await expect.poll(count).toBe(312);

    await scrollTo(page, 0.6);
    await expect.poll(count).toBeGreaterThan(560);
    // Duas fileiras à vista logo abaixo da barra, com o contador.
    const pinned = await page.evaluate(() => {
      const bar = document.querySelector(".bar").getBoundingClientRect();
      const pieces = [...document.querySelectorAll(".map > i")].map((piece) => piece.getBoundingClientRect());
      const tops = pieces.filter((piece) => piece.top >= bar.bottom - 0.5).map((piece) => Math.round(piece.top));
      return { rows: new Set(tops).size, distance: Math.min(...tops) - bar.bottom };
    });
    expect(pinned.rows).toBe(2);
    expect(pinned.distance).toBeLessThan(3);
    await expect(page.locator(".counter")).toBeInViewport({ ratio: 1 });
    await shoot(page, "middle");

    // Rolar de volta não apaga pedaço.
    const before = await count();
    await scrollTo(page, 0);
    expect(await count()).toBeGreaterThanOrEqual(before);

    await scrollTo(page, 1);
    await expect(page.locator(".counter")).toHaveText(/semeando\s+768 de 768.*100%/);
    await expect(page.locator(`#${ROWS[0]} .state`)).toHaveText("semeando");
    await expect(page.locator(".map > i[class]:not([class=''])")).toHaveCount(0);
    await shoot(page, "end");
  });
}

test("closing the last open row fills the map when nothing is left to scroll", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/index.html");
  await expect(page.locator("[data-count]")).toHaveText("312");
  await rowOf(page, ROWS[3]).click();
  await expect(page.locator("[data-count]")).toHaveText("768");
});

for (const [width, height] of [[375, 812], [1440, 900]]) {
  test(`links open the row and stop below the pinned map, ${width} px`, async ({ page }) => {
    await page.setViewportSize({ width, height });
    await page.goto("/index.html");
    const last = page.locator(`#${ROWS[3]}`);
    await rowOf(page, ROWS[3]).click();
    await expect(last).not.toHaveAttribute("open");
    await page.getByRole("link", { name: "Limites", exact: true }).click();
    await expect(last).toHaveAttribute("open");
    const title = page.getByRole("heading", { name: "Limites conhecidos" });
    await expect(title).toBeInViewport({ ratio: 1 });
    const map = await page.locator(".map").boundingBox();
    expect((await title.boundingBox()).y).toBeGreaterThanOrEqual(map.y + map.height - 1);
  });

  test.describe(`without JavaScript, ${width} px`, () => {
    test.use({ javaScriptEnabled: false, viewport: { width, height } });

    test("the map is complete and every row opens", async ({ page }) => {
      await page.goto("/index.html");
      await expect(page.locator(".counter")).toHaveText(FULL);
      await expect(page.locator(".counter .state")).toHaveText("semeando");
      await expect(page.locator(".map > i:not([class])")).toHaveCount(768);
      await shoot(page, "fold");
      for (const name of ROWS.slice(0, 3)) await rowOf(page, name).click();
      for (const name of ROWS) await expect(page.locator(`#${name} h2`).first()).toBeVisible();
      // Sem JavaScript não há scrollTo: a foto inteira precisa sair do alto, com o mapa solto.
      await page.keyboard.press("Home");
      await expect(page.getByRole("link", { name: "Compilar", exact: true })).toBeInViewport({ ratio: 1 });
      await expect.poll(async () => (await page.locator(".map").boundingBox()).y).toBeGreaterThan(0);
      await shoot(page, "open", true);
    });
  });
}

for (const width of [375, 1440]) {
  test(`design system, ${width} px`, async ({ page }) => {
    const errors = watch(page);
    await page.setViewportSize({ width, height: 900 });
    await page.goto("/docs/design-system.html");
    await expect(page.locator(".counter")).toHaveText(/312 de 768/);
    expect(await page.evaluate(inspect)).toEqual([]);
    await shoot(page, "design-system", true);
    await page.getByRole("button", { name: "Claro" }).click();
    expect(await page.evaluate(inspect)).toEqual([]);
    expect(errors).toEqual([]);
  });
}

test("the video only loads when asked and says what it shows", async ({ page }) => {
  await page.goto("/index.html");
  const video = page.locator("video");
  await expect(video).toBeVisible();
  const { autoplay, controls, muted, paused, preload, poster, src } = await video.evaluate((node) => ({
    autoplay: node.autoplay, controls: node.controls, muted: node.muted, paused: node.paused, preload: node.preload, poster: node.poster, src: node.src,
  }));
  expect({ autoplay, controls, muted, paused, preload }).toEqual({ autoplay: false, controls: true, muted: true, paused: true, preload: "none" });
  const typeOf = (url) => page.evaluate(async (address) => (await fetch(address)).headers.get("content-type"), url);
  expect(await typeOf(poster)).toBe("image/png");
  expect(await typeOf(src)).toBe("video/mp4");
  await expect(video).toHaveAccessibleName(/três torrents/);
  await expect(video).toHaveAccessibleDescription(/pausado no meio/);
});

test("Tab reaches every control with visible focus", async ({ page, browserName }) => {
  await page.setViewportSize({ width: 375, height: 812 });
  await page.goto("/index.html");
  // No Safari do macOS, o Tab sozinho pula os links.
  const key = browserName === "webkit" && process.platform === "darwin" ? "Alt+Tab" : "Tab";
  const total = await page.evaluate(() => {
    window.seen = new Set();
    window.withoutOutline = [];
    return document.querySelectorAll("a, summary, video").length;
  });
  for (let press = 0; press < 60; press += 1) {
    await page.keyboard.press(key);
    const reached = await page.evaluate(() => {
      const node = document.activeElement;
      if (node.matches("a, summary, video")) window.seen.add(node);
      // O vídeo mostra o foco nos controles dele, que são do navegador.
      if (node.matches("a, summary") && getComputedStyle(node).outlineStyle !== "solid") window.withoutOutline.push(node.textContent);
      return window.seen.size;
    });
    if (press === 0) await expect(page.locator(".skip")).toBeFocused();
    if (reached === total) break;
  }
  expect(await page.evaluate(() => window.seen.size)).toBe(total);
  expect(await page.evaluate(() => window.withoutOutline)).toEqual([]);

  // Enter abre a linha em foco.
  await rowOf(page, ROWS[1]).focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("heading", { name: /Cada estado da lista/ })).toBeVisible();
});
