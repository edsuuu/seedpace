import { mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig } from "@playwright/test";

// No macOS o Firefox não abre se não puder criar a pasta dele em ~/Library: aqui ele usa esta.
const casaDoFirefox = fileURLToPath(new URL(".firefox", import.meta.url));
mkdirSync(casaDoFirefox, { recursive: true });

export default defineConfig({
  testMatch: "pagina.spec.mjs",
  outputDir: "resultados",
  fullyParallel: true,
  forbidOnly: Boolean(process.env.CI),
  workers: 2,
  reporter: [["list"], ["json", { outputFile: "resultados/results.json" }]],
  use: { baseURL: "http://correnteza.test", locale: "pt-BR", screenshot: { mode: "on", fullPage: true } },
  projects: [
    { name: "chromium", use: { browserName: "chromium" } },
    { name: "firefox", use: { browserName: "firefox", launchOptions: { env: { ...process.env, CFFIXED_USER_HOME: casaDoFirefox } } } },
    { name: "webkit", use: { browserName: "webkit" } },
  ],
});
