// A cartela de quem joga: convidado ou anfitrião.
import { LETTERS, PRIZES, h, spoken, toast } from "./ui.js";

export const memory = {
  get: (k, or) => JSON.parse(localStorage.getItem(`bingo/${k}`) ?? "null") ?? or,
  set: (k, v) => localStorage.setItem(`bingo/${k}`, JSON.stringify(v)),
};

/** Guarda as marcas da sala e desenha cartelas. `claim` pede o bingo; `redraw` atualiza a tela. */
export function player(room, claim, redraw) {
  let auto = memory.get("auto", false);
  let marks = memory.get(`marks/${room}`, { game: 0, on: {} });

  function mark(code, n) {
    const on = new Set(marks.on[code]);
    on.has(n) ? on.delete(n) : on.add(n);
    marks.on[code] = [...on];
    memory.set(`marks/${room}`, marks);
    redraw();
  }

  function card({ code, mode, grid }, game, claiming) {
    const drawn = new Set(game?.drawn);
    if (game && marks.game !== game.id) marks = { game: game.id, on: {} };
    const mine = new Set(marks.on[code]);
    const cell = (n, r, c) => {
      if (n === 0 && mode === "90") return h("td.void");
      const on = n === 0 || (drawn.has(n) && (auto || mine.has(n)));
      const bean = on && h("span.bean", { style: `--r:${(n * 47 + c * 31 + r * 17) % 360}deg` });
      return h("td", {}, h(`button${on ? ".on" : ""}`, {
        "data-key": `${code}/${n}`,
        "aria-pressed": String(on),
        "aria-label": n ? spoken(mode, n) : "Casa livre",
        onclick: () => n && !auto && (drawn.has(n) ? mark(code, n) : toast(`O ${n} ainda não saiu`, false)),
      }, n ? String(n) : "", bean || ""));
    };
    const won = game?.prizes.filter((p) => p.winners.some((w) => w.code === code)).map((p) => PRIZES[p.prize]);
    return h(`section.card.m${mode}`, {},
      h("table", {},
        mode === "75" && h("thead", {}, h("tr", {}, [...LETTERS].map((l, i) => h("th", {}, h(`span.c${i}`, {}, l))))),
        h("tbody", {}, grid.map((row, r) => h("tr", {}, row.map((n, c) => cell(n, r, c)))))),
      h("footer", {}, h("span", {}, won?.length ? `Ganhou: ${won.join(", ")}` : code),
        h("button", { disabled: !game || game.over || !drawn.size || claiming, onclick: () => claim(code) },
          claiming ? "Conferindo…" : "Bingo!")));
  }

  const autoMark = () => h("label.check", {}, h("input", {
    type: "checkbox", checked: auto,
    onchange: (e) => { memory.set("auto", (auto = e.target.checked)); e.target.blur(); redraw(); },
  }), "Marcar sozinho");
  return { card, autoMark };
}
