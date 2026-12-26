// Peças comuns às telas.
import { call, expiry, pass } from "./engine.js";

export const $ = (s, root = document) => root.querySelector(s);

/** h("button.big", { onclick }, "texto", outroElemento) */
export function h(spec, props = {}, ...kids) {
  const [tag, ...classes] = spec.split(".");
  const el = document.createElement(tag || "div");
  if (classes.length) el.className = classes.join(" ");
  for (const [k, v] of Object.entries(props)) {
    if (k.startsWith("on")) el[k] = v;
    else if (k === "style") el.style.cssText = v;
    else if (v === true) el.setAttribute(k, "");
    else if (v !== false && v != null) el.setAttribute(k, v);
  }
  el.append(...kids.flat().filter((k) => k != null && k !== false));
  return el;
}

/** O caminho de volta, sempre no alto à esquerda. */
export const back = (onclick) => h("button.plain.back", { onclick, "aria-label": "Voltar ao início" }, "‹ Início");

export const LETTERS = "BINGO";
export const columnOf = (mode, n) => (mode === "75" ? Math.floor((n - 1) / 15) : Math.min(Math.floor(n / 10), 8));
export const colorOf = (mode, n) => `c${mode === "75" ? columnOf(mode, n) : Math.floor((n - 1) / 18)}`;
export const PRIZES = { line: "Linha", two_lines: "Duas linhas", full: "Cartela cheia" };

export function ball(mode, n, size = "") {
  return h(`div.ball.${colorOf(mode, n)}${size && "." + size}`, { "aria-label": spoken(mode, n) },
    mode === "75" ? h("small", {}, LETTERS[columnOf(mode, n)]) : null, h("b", {}, String(n)));
}
/** Todos veem de onde saem as bolas: no globo quem toca nos números é o anfitrião. */
export const tally = (g) => `${g.drawn.length} de ${g.mode} bolas${g.globe ? " · globo de verdade" : ""}`;
export const spoken = (mode, n) => (mode === "75" ? `${LETTERS[columnOf(mode, n)]} ${n}` : String(n));

export function qr(text, label = "QR Code do convite") {
  const { size, path } = call("qr", { text });
  const box = h("div.qr", { role: "img", "aria-label": label });
  box.innerHTML = `<svg viewBox="0 0 ${size} ${size}" shape-rendering="crispEdges"><rect width="100%" height="100%" fill="#fff"/><path d="${path}" fill="#0c1c31"/></svg>`;
  return box;
}

/** Não redesenha com o dedo na tela: trocar o botão no meio do toque faria o toque se perder. */
export function calmly(draw) {
  let down = false, pending, timer;
  const flush = () => { const args = pending; pending = null; if (args) draw(...args); };
  addEventListener("pointerdown", () => { clearTimeout(timer); down = true; }, true);
  for (const end of ["pointerup", "pointercancel"]) addEventListener(end, () => (timer = setTimeout(() => { down = false; flush(); }, 60)), true);
  return (...args) => { pending = args; if (!down) flush(); };
}

export const spaced = (number) => `${number.slice(0, 4)} ${number.slice(4)}`;

/** Convite que qualquer participante pode passar adiante: link, QR Code e número da sala. */
export function invitePanel(url, number, native) {
  const text = `Vem jogar bingo com a gente! ${url}`;
  const copy = async () => {
    // Fora de HTTPS o navegador não oferece `clipboard`.
    if (navigator.clipboard) await navigator.clipboard.writeText(url);
    else {
      const area = document.body.appendChild(h("textarea"));
      area.value = url;
      area.select();
      document.execCommand("copy");
      area.remove();
    }
    toast("Link copiado");
  };
  return h("div.stack", {},
    h("div.invite", {}, qr(url), h("div.stack", {},
      number && !pass(url) && h("p", {}, "Número da sala", h("strong.number", {}, spaced(number))),
      h("p", {}, "Entra pelo navegador, só com o nome."),
      pass(url) && h("p", {}, `O convite vale até ${new Date(expiry(url)).toLocaleTimeString("pt-BR", { hour: "2-digit", minute: "2-digit" })}.`))),
    h("div.row", {},
      // Abre o WhatsApp do aparelho sem passar o link por nenhum site.
      native ? h("button.go", { onclick: () => native("share", { text }) }, "Mandar convite")
        : h("a.button.go", { href: `whatsapp://send?text=${encodeURIComponent(text)}` }, "Mandar no WhatsApp"),
      !native && navigator.share && h("button", { onclick: () => navigator.share({ text }).catch(() => {}) }, "Outro app"),
      !native && h("button", { onclick: copy }, "Copiar link")));
}

/** O que conta como linha nas 75 bolas. */
const anyLine = (diagonal) => (diagonal ? "Linha, coluna ou diagonal" : "Linha ou coluna");

/** O que está em disputa, ou quem acabou de ganhar. */
export function headline(game) {
  if (!game) return "Aguardando o anfitrião começar";
  if (game.check) {
    const { ok, name, prize } = game.check;
    if (!ok) return `${name}: ainda não fechou`;
    // Todos os que fecharam nesta mesma bola dividem o prêmio.
    const names = game.prizes.find((p) => p.prize === prize).winners.filter((w) => w.balls === game.drawn.length).map((w) => w.name);
    return `${PRIZES[prize]}: ${new Intl.ListFormat("pt-BR").format([...new Set(names)])}!`;
  }
  if (game.over) return "Fim da partida";
  if (game.paused) return "Sorteio pausado";
  const open = game.prizes.find((p) => !p.winners.length);
  return open ? `Valendo: ${open.prize === "line" && game.mode === "75" ? anyLine(game.diagonal) : PRIZES[open.prize]}` : "Todos os prêmios já saíram";
}

export const PATHS = { direct: "Direta", relay: "Relay", off: "Sem conexão" };
export const linkText = (l) => (l.path === "off" ? PATHS.off : `${PATHS[l.path]}${l.rtt == null ? "" : ` · ${l.rtt} ms`}`);

let gone;
export function toast(text, ok = true) {
  $("#toast")?.remove();
  // Dentro da janela aberta, se houver: ela cobre o resto da página.
  ($("dialog[open]") ?? document.body).append(h(`div.toast${ok ? "" : ".bad"}`, { id: "toast", role: "status" }, text));
  clearTimeout(gone);
  gone = setTimeout(() => $("#toast")?.remove(), 3500);
}

export async function stayAwake() {
  const ask = () => document.hidden || navigator.wakeLock?.request("screen").catch(() => {});
  document.addEventListener("visibilitychange", ask);
  ask();
}
