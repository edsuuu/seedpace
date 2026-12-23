// Refaz no canal os retratos gravados em dados.js. O HTML já vem com o último: sem JavaScript, ou com
// "reduzir movimento", é o que fica na tela.
(() => {
  const fluxo = document.querySelector("[data-fluxo]");
  const retratos = window.RETRATOS;
  if (!fluxo || !retratos || matchMedia("(prefers-reduced-motion: reduce)").matches) return;

  // O laço do motor publica a cada meio segundo.
  const INTERVALO = 500;
  const canal = fluxo.querySelector(".canal");
  const celulas = [...canal.children];
  const botao = fluxo.querySelector("button");
  const campo = (nome) => fluxo.querySelector(`[data-campo="${nome}"]`);
  const mib = (bytes) => (bytes / 1048576).toFixed(1).replace(".", ",");
  let proximo;

  function mostrar(retrato) {
    const { estado, baixado, tamanho, descida, resta, canal: niveis } = retrato;
    const porcento = Math.floor((baixado * 100) / tamanho);
    const baixando = estado === "baixando";
    fluxo.className = `fluxo estado-${estado === "na_fila" ? "fila" : estado}`;
    campo("estado").textContent = estado.replace("_", " ");
    campo("baixado").textContent = `${mib(baixado)} de ${mib(tamanho)} MiB`;
    campo("descida").textContent = baixando ? `${mib(descida)} MiB/s` : "–";
    campo("resta").textContent = baixando && resta !== null ? (resta > 0 ? `${resta} s` : "menos de 1 s") : "–";
    canal.setAttribute("aria-valuenow", porcento);
    celulas.forEach((celula, indice) => {
      const nivel = niveis[indice] / 255;
      const antes = Number(celula.style.getPropertyValue("--n") || 1);
      celula.style.setProperty("--n", nivel);
      // Um pedaço perdido no meio ainda precisa aparecer.
      celula.style.minHeight = nivel > 0 ? "2px" : "0";
      celula.classList.toggle("recem", nivel > antes);
    });
  }

  function tocar(indice) {
    mostrar(retratos[indice]);
    if (indice + 1 < retratos.length) {
      proximo = setTimeout(tocar, INTERVALO, indice + 1);
      return;
    }
    canal.classList.add("passada");
    fluxo.dataset.fim = "";
  }

  function repetir() {
    clearTimeout(proximo);
    delete fluxo.dataset.fim;
    canal.classList.remove("passada");
    // Esvaziar é na hora: a água só se move quando chega.
    canal.style.setProperty("--chegada", "0ms");
    tocar(0);
    canal.getBoundingClientRect();
    canal.style.removeProperty("--chegada");
  }

  celulas.forEach((celula, indice) => celula.style.setProperty("--i", indice));
  botao.hidden = false;
  botao.addEventListener("click", repetir);
  repetir();
})();
