// O Bingo instalado pelo navegador é a página inicial: dali se entra em uma sala ou se comanda o jogo.
import { memory } from "./card.js";
import { native } from "./native.js";
import { h } from "./ui.js";

/** Guarda as telas e os áudios para abrir sem rede. Quem só abre um convite não baixa nada disso. */
export const offline = () => native || navigator.serviceWorker?.register("sw.js").catch(() => {});

/** Se há uma versão nova já guardada, passa a ela. Só na página inicial, onde não há jogo para interromper. */
export async function renew() {
  const next = !native && (await navigator.serviceWorker?.getRegistration())?.waiting;
  if (!next) return;
  navigator.serviceWorker.addEventListener("controllerchange", () => location.reload(), { once: true });
  next.postMessage("now");
}

let ask, show = () => {};
addEventListener("beforeinstallprompt", (e) => { e.preventDefault(); ask = e; show(); });
addEventListener("appinstalled", () => document.querySelector(".install")?.remove());

const share = () => {
  const box = h("i.share", { role: "img", "aria-label": "Compartilhar" });
  box.innerHTML = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 15V3M8 6.500 12 3l4 3.500M8 10H6v11h12V10h-2"/></svg>';
  return box;
};

/** Onde tocar no iPhone, que não deixa o site instalar sozinho. O texto serve para Safari, Chrome, Vivaldi e os outros. */
function steps() {
  // Dentro de outro app (Instagram, Facebook…) essa opção não existe.
  if (!/Safari\//.test(navigator.userAgent)) return [h("li", {}, "Abra esta página no navegador: a opção costuma ficar no botão ⋯."), h("li", {}, "Lá, toque em ", share(), " e em “Adicionar à Tela de Início”.")];
  return [h("li", {}, "Toque em ", share(), ", na barra do navegador ou no menu dele."), h("li", {}, "Escolha “Adicionar à Tela de Início”.")];
}

/** O aviso para instalar, por cima da página inicial. Nunca aparece no app nem no Bingo já instalado. */
export function offerInstall() {
  if (native || navigator.standalone || matchMedia("(display-mode: standalone)").matches) return;
  if (Date.now() < memory.get("install-later", 0)) return;
  const apple = /iPhone|iPad/.test(navigator.userAgent) || (/Mac/.test(navigator.userAgent) && navigator.maxTouchPoints > 1);
  show = () => {
    document.querySelector(".install")?.remove();
    const box = h("aside.install", { "aria-label": "Instalar o Bingo" },
      h("div.row", {}, h("img", { src: "icon-192.png", alt: "", width: 56, height: 56 }),
        h("div", {}, h("h2", {}, "Instale o Bingo"), h("p", {}, "Abre como um app, sem loja."))),
      ask ? null : h("ol", {}, steps()),
      h("div.row", {},
        h("button.plain", { onclick: () => { memory.set("install-later", Date.now() + 14 * 86_400_000); box.remove(); } }, "Agora não"),
        ask ? h("button.go", { onclick: async () => { ask.prompt(); await ask.userChoice; ask = undefined; box.remove(); } }, "Instalar") : null));
    document.body.append(box);
  };
  if (ask || apple) show();
}
