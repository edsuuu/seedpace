// Ler a página é baixar o torrent: os pedaços acendem fora de ordem conforme a rolagem.
// O HTML já vem com o mapa completo. Sem JavaScript, ou com "reduzir movimento", é o que fica na tela.
(() => {
  // Link para dentro de uma linha fechada: abre antes de o navegador rolar até lá.
  function openRowOf(hash) {
    const row = document.getElementById(hash.slice(1))?.closest("details");
    if (row) row.open = true;
  }
  document.addEventListener("click", (event) => {
    const link = event.target.closest('a[href^="#"]');
    if (link) openRowOf(link.hash);
  });
  openRowOf(location.hash);

  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;

  const START = 312;
  const PIECE_KIB = 64;
  // Medida na janela com distribuicao-exemplo.iso: está em site/media/window-list-dark-1440x900.png.
  const RATE_KIB = 343.1;

  const map = document.querySelector(".map");
  const pieces = [...map.children];
  const counter = document.querySelector("[data-count]");
  const percent = document.querySelector("[data-percent]");
  const traffic = document.querySelector("[data-traffic]");
  const order = drawOrder(pieces.length);
  let shown = 0;
  let target = 0;
  let running = false;

  // Cada pessoa manda alguns pedaços seguidos. A semente é fixa para a prova repetir.
  function drawOrder(total) {
    let seed = 768;
    const random = (limit) => (seed = (seed * 48271) % 2147483647) % limit;
    const runs = [];
    for (let first = 0; first < total;) {
      const length = Math.min(1 + random(6), total - first);
      runs.push(Array.from({ length }, (_, offset) => first + offset));
      first += length;
    }
    for (let last = runs.length - 1; last > 0; last -= 1) {
      const other = random(last + 1);
      [runs[last], runs[other]] = [runs[other], runs[last]];
    }
    return runs.flat();
  }

  function stateOf(place) {
    if (place < shown) return "";
    if (place < shown + 6) return "verifying";
    if (place < shown + 24) return "arriving";
    return place % 48 === 40 ? "failed" : "missing";
  }

  function paint() {
    order.forEach((piece, place) => {
      const state = stateOf(place);
      if (pieces[piece].className !== state) pieces[piece].className = state;
    });
    const done = shown === pieces.length;
    counter.textContent = shown;
    percent.textContent = Math.floor((shown * 100) / pieces.length);
    map.setAttribute("aria-valuenow", shown);
    map.setAttribute("aria-valuetext", `${shown} de ${pieces.length} pedaços`);

    const seconds = Math.ceil(((pieces.length - shown) * PIECE_KIB) / RATE_KIB);
    const left = seconds < 60 ? `${seconds} s` : `${Math.floor(seconds / 60)} min ${seconds % 60} s`;
    traffic.innerHTML = done ? "" : `<span>${RATE_KIB.toLocaleString("pt-BR")} KiB/s</span><span>resta ${left}</span>`;
    for (const state of document.querySelectorAll("[data-state]")) {
      const word = done ? "semeando" : "baixando";
      if (state.lastElementChild.textContent === word) continue;
      state.lastElementChild.textContent = word;
      state.querySelector("use").setAttribute("href", done ? "#i-seeding" : "#i-downloading");
    }
  }

  function step() {
    shown += Math.ceil((target - shown) / 12);
    paint();
    running = shown < target;
    if (running) requestAnimationFrame(step);
  }

  // Pedaço que chegou não volta: rolar para cima não apaga nada.
  function follow() {
    const room = document.documentElement.scrollHeight - innerHeight - 1;
    const progress = room > 0 ? Math.min(1, scrollY / room) : 1;
    target = Math.max(target, START + Math.round((pieces.length - START) * progress));
    if (running || shown === target) return;
    running = true;
    requestAnimationFrame(step);
  }

  paint();
  follow();
  addEventListener("scroll", follow, { passive: true });
  addEventListener("resize", follow);
  // Fechar uma linha pode deixar a página sem rolagem. O toggle não sobe: por isso a captura.
  document.addEventListener("toggle", follow, true);
})();
