// Tela do convidado: abre pelo link do convite, sem instalar nada.
import { Session, call, expiry, here, invitation, load } from "./engine.js";
import { $, LETTERS, PRIZES, ball, calmly, h, headline, invitePanel, linkText, spoken, stayAwake, toast } from "./ui.js";

const app = $("#app");
const link = here();
await load();
const { room } = call("room", { link });
addEventListener("hashchange", () => location.reload());

const memory = {
  get: (k, or) => JSON.parse(localStorage.getItem(`bingo/${k}`) ?? "null") ?? or,
  set: (k, v) => localStorage.setItem(`bingo/${k}`, JSON.stringify(v)),
};
let auto = memory.get("auto", false);
let marks = { game: 0, on: {} };
let view, session;

const nameField = () => h("input", { type: "text", maxlength: 24, value: memory.get("name", ""), autocomplete: "given-name", required: true });

/** Sem convite na mão: entra pelo número que aparece na TV. */
function welcome() {
  const name = nameField();
  const number = h("input", { type: "text", inputmode: "numeric", autocomplete: "off", maxlength: 9, placeholder: "0000 0000", required: true });
  const go = h("button.go", {}, "Entrar na sala");
  app.replaceChildren(
    h("h1", {}, "Bingo"),
    h("form.stack", {
      async onsubmit(e) {
        e.preventDefault();
        go.disabled = true;
        const invite = await invitation(location.origin, number.value);
        go.disabled = false;
        if (invite === "closed") return toast("Muita gente errou o número. Espere um pouco ou use o QR Code.", false);
        if (!invite) return toast("Não achei essa sala. Confira o número na TV.", false);
        memory.set("name", name.value.trim());
        memory.set("enter", true);
        location.hash = invite;
      },
    }, h("label.field", {}, "Número da sala", number), h("label.field", {}, "Seu nome", name), go),
    h("p", {}, "Se tiver o QR Code ou o link do convite, é só abrir: ele já traz a sala."),
    h("p", {}, "Vai comandar o jogo? ", h("a", { href: "host.html", style: "color:var(--go)" }, "Abrir como anfitrião")));
}

function askName() {
  const name = nameField();
  app.replaceChildren(
    h("h1", {}, "Bingo"),
    h("form.stack", {
      onsubmit(e) {
        e.preventDefault();
        memory.set("name", name.value.trim());
        enter(name.value.trim());
      },
    }, h("label.field", {}, "Seu nome", name), h("button.go", {}, "Entrar na sala")));
  name.focus();
}

async function enter(name) {
  localStorage.removeItem("bingo/enter");
  stayAwake();
  marks = memory.get(`marks/${room}`, marks);
  session = new Session({
    server: location.origin,
    key: `bingo/room/${room}`,
    on: { view: calmly(draw), notice: toast, event: (e) => e.k === "ball" && navigator.vibrate?.(60) },
  });
  await session.start({ fn: "join", role: "guest", name, link });
}

function mark(code, n) {
  const on = new Set(marks.on[code]);
  on.has(n) ? on.delete(n) : on.add(n);
  marks.on[code] = [...on];
  memory.set(`marks/${room}`, marks);
  session.view();
}

function draw(v) {
  const before = view?.game?.drawn.length ?? 0;
  view = v;
  const { game } = v;
  if (game && marks.game !== game.id) marks = { game: game.id, on: {} };
  const drawn = game?.drawn ?? [];
  const last = drawn.slice(-6).reverse();
  const started = game && !game.over && drawn.length > 0;
  const live = game && !game.over && game.prizes.some((p) => !p.winners.length);
  const focus = document.activeElement?.dataset?.key;
  app.replaceChildren(...[
    h("div.spread", {}, h("h2", {}, headline(game)),
      h("button.plain", { onclick: details }, h(`span.link.${v.host.path}`, {}, v.host.path === "off" ? "Sem conexão" : v.name))),
    v.host.path === "off" && h("div.alert", { role: "status" }, Date.now() > expiry(link)
      ? "O prazo deste convite acabou. Peça um link novo." : v.relay
      ? "O anfitrião saiu ou bloqueou o celular. O jogo continua quando ele voltar."
      : "Sem internet. Tentando reconectar…"),
    last.length > 0 && h("div.now", {}, ball(game.mode, last[0], `huge${drawn.length > before ? ".fresh" : ""}`),
      h("div.stack", {}, h("div.last", {}, last.slice(1, 5).map((n) => ball(game.mode, n))), h("p", {}, `${drawn.length} de ${game.mode} bolas`))),
    v.out && h("div.alert", { role: "status" }, live ? "Você está de fora desta partida. Na próxima você volta automaticamente." : "Você vai pular a próxima partida. Na seguinte você volta automaticamente."),
    v.out && h("button.go", { onclick: () => session.input("sit_out", { on: false }) }, "Voltar a jogar"),
    ...(v.out ? [] : v.cards).map((c) => card(c, game, new Set(drawn))),
    v.cards.length === 0 && !v.out && h("p", {}, "Esperando o anfitrião mandar sua cartela."),
    h("div.row", {},
      !v.out && h("label.check", {}, h("input", { type: "checkbox", checked: auto, onchange: (e) => { memory.set("auto", (auto = e.target.checked)); session.view(); } }), "Marcar sozinho"),
      h("button", { onclick: () => popup(() => [h("h2", {}, "Convidar alguém"), invitePanel(link, view.number)]) }, "Convidar"),
      !started && !v.out && v.cards.length > 0 && h("button", { onclick: () => session.input("swap") }, "Trocar cartela"),
      !v.out && v.cards.length > 0 && h("button", { onclick: () => session.input("sit_out", { on: true }) }, live ? "Ficar de fora desta partida" : "Pular a próxima partida")),
  ].filter(Boolean));
  if (focus) $(`[data-key="${focus}"]`)?.focus();
}

function card({ code, mode, grid }, game, drawn) {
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
      h("button", { disabled: !game || game.over || !drawn.size || view.claiming, onclick: () => session.input("claim", { code }) },
        view.claiming ? "Conferindo…" : "Bingo!")));
}

const details = () => popup(() => [
  h("h2", {}, "Conexão"),
  h("ul.people", {},
    h("li", {}, "Anfitrião", h(`span.link.${view.host.path}`, {}, linkText(view.host))),
    h("li", {}, "Orquestrador", h(`span.link.${view.relay ? "direct" : "off"}`, {}, view.relay ? "Ligado" : "Desligado"))),
  h("p", {}, view.host.path === "direct" ? "Seu celular fala direto com o do anfitrião."
    : view.host.path === "relay" ? "As mensagens passam cifradas pelo orquestrador enquanto a conexão direta não funciona." : "Tentando reconectar."),
], 1000);

function popup(content, every) {
  const box = h("dialog", { onclose: () => { clearInterval(timer); box.remove(); } });
  const fill = () => box.replaceChildren(h("div.stack", {}, ...content(), h("button", { onclick: () => box.close() }, "Fechar")));
  const timer = every && setInterval(fill, every);
  fill();
  document.body.append(box);
  box.showModal();
}

if (!room) welcome();
else if (localStorage.getItem(`bingo/room/${room}`) || memory.get("enter")) enter(memory.get("name", ""));
else askName();
