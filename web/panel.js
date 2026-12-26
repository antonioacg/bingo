// O painel da TV. Serve à página do receiver e à imagem que o iPhone gera.
import { pass } from "./engine.js";
import { LETTERS, ball, colorOf, h, headline, qr, spaced, tally } from "./ui.js";

export function board(game, make = (n, on) => h(`i${on ? ".on" : ""}`, {}, String(n))) {
  const drawn = new Set(game.drawn);
  const by75 = game.mode === "75";
  const rows = by75 ? 5 : 9, size = by75 ? 15 : 10;
  return h(`div.board${by75 ? "" : ".m90"}`, {}, Array.from({ length: rows }, (_, r) =>
    h(`div.${by75 ? "c" + r : ""}`, {}, by75 ? h("b", {}, LETTERS[r]) : null,
      Array.from({ length: size }, (_, i) => {
        const n = r * size + i + 1;
        const cell = make(n, drawn.has(n));
        if (!by75) cell.classList.add(colorOf(game.mode, n));
        return cell;
      }))));
}

export function panel(view, invite) {
  const { game } = view;
  const number = !pass(invite) && view.number;
  const site = invite?.split("//")[1].split("/")[0];
  if (!game || (!game.drawn.length && !game.over)) {
    return h(`div.tv.wait${pass(invite) ? ".dense" : ""}`, {},
      h("div", {}, h("h1", {}, "Bingo"), h("p", {}, invite ? "Aponte a câmera do celular para entrar na sala." : "A partida já vai começar."),
        invite && number && h("p", { style: "margin-top:1.2em" }, `Ou abra ${site} e digite`), invite && number && h("strong", {}, spaced(number))),
      invite ? h("div", { style: "width:100%" }, qr(invite)) : h("div"),
      h("p", { style: "grid-column:1/-1" }, headline(game)));
  }
  const last = game.drawn.slice(-7).reverse();
  // Com passe o QR Code tem quadradinhos demais para ler pequeno; aí quem convida é o celular de alguém.
  const corner = invite && !pass(invite);
  const people = view.people?.filter((p) => p.role === "guest" && p.link.path !== "off").length;
  return h(`div.tv${corner ? ".open" : ""}`, {},
    h(`div.headline${game.check?.ok ? ".won" : ""}`, {}, headline(game)),
    h("div.spot", {}, last.length ? ball(game.mode, last[0], "huge") : null),
    board(game),
    h("div.last", {}, last.slice(1, 6).map((n) => ball(game.mode, n))),
    h("div.side", {}, h("span", {}, tally(game)),
      h("span", {}, game.auto && !game.paused ? `Uma bola a cada ${game.interval} s` : ""),
      h("span", {}, number ? `Sala ${spaced(number)}` : people ? `${people} na sala` : "")),
    // Quem chega no meio também entra: o QR Code fica ao lado do número da sala.
    corner && h("div.join", {}, qr(invite)));
}
