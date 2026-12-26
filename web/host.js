// Tela do anfitrião. Roda dentro do app do iPhone e também no navegador, aberta pela página inicial.
import { call, expiry, load, pass, roomLink, Session } from "./engine.js";
import { $, back, ball, calmly, columnOf, h, headline, invitePanel, LETTERS, linkText, PRIZES, qr, stayAwake, tally, toast } from "./ui.js";
import { canScan, scan } from "./scan.js";
import { player } from "./card.js";
import { board } from "./panel.js";
import { announce, hush, unlock } from "./voice.js";
import { offline } from "./install.js";
import { home, native, opener, store } from "./native.js";

const UNKNOWN = 255;
const app = $("#app"), tabs = $("#tabs");
let tab = "game", view, session, cast = { state: "none" };
const defaults = { server: home, mode: "75", prizes75: null, prizes90: null, auto: false, globe: false, diagonal: true, mark: true, call: false, interval: 8, voice: "letter" };
const prefs = { ...defaults, ...JSON.parse((await store.get("prefs")) ?? "{}") };
// O orquestrador é sempre o de `home`; só o passe pode vir junto, e quem o guarda é a página inicial.
if (!home || !pass(prefs.server) || new URL(prefs.server).origin !== new URL(home).origin) prefs.server = home;
const keep = (change) => {
  Object.assign(prefs, change);
  store.set("prefs", JSON.stringify(prefs));
};
const send = (op, args) => session.input(op, args);
/** O endereço em uso: vencido o passe, volta ao de casa. */
const address = () => (expiry(prefs.server) < Date.now() ? defaults.server : prefs.server);
const invite = () => (address() ? roomLink(address(), view.fragment) : null);

await load();
session = new Session({
  server: address(), key: "room", store, open: opener(address),
  on: {
    view(v) { view = v; redraw(); toTv(); },
    // Mudar as configurações antes da primeira bola refaz a mesma partida: já foi anunciada.
    event(e) { if (e.k !== "new" || e.game !== view?.game?.id) announce(e, e.mode ?? view.game.mode, prefs.voice, view?.game?.call); },
    notice: toast,
    scanned: ({ grid, unread }) => grid ? edit(grid, unread) : toast("Não achei a cartela. Enquadre só ela, de cima, com boa luz.", false),
    looked: result,
    print,
  },
});
stayAwake();
if (!native) offline();
setInterval(() => session.server !== address() && (session.use(address()), draw()), 2000);
addEventListener("pointerdown", () => prefs.voice !== "off" && !native && unlock(), { once: true });
if (native) {
  const heard = window.native;
  window.native = (event) => { heard(event); if (event.cast) onTv(event.cast); };
}
function onTv(now) {
  cast = now;
  // O aviso pode chegar antes de a sala abrir.
  if (view) draw(), toTv(true);
}
let sent = "";
function toTv(force) {
  if (!native || cast.state !== "on") return;
  const key = JSON.stringify([view.game, view.number, view.people.map((p) => p.link.path)]);
  if (!force && key === sent) return;
  sent = key;
  // A cartela do anfitrião não vai para a TV.
  native("tv", { view: { ...view, me: undefined }, invite: invite() });
}

// ---- telas ----

const redraw = calmly(draw);
const TABS = { game: "Jogo", mine: "Minha cartela", cards: "Cartelas", room: "Sala" };
let hand;
/** Só depois de a sala existir. */
const mine = () => (hand ??= player(session.room, (code) => send("claim", { code }), () => session.view()));
function draw() {
  tabs.hidden = false;
  tabs.replaceChildren(...Object.entries(TABS).map(([k, name]) =>
    h("button", { "aria-current": String(tab === k), onclick: () => { tab = k; draw(); scrollTo(0, 0); } }, name)));
  // Não troca a tela debaixo de quem está digitando ou arrastando.
  if (app.dataset.tab === tab && app.contains(document.activeElement) && document.activeElement.matches("input")) return;
  app.dataset.tab = tab;
  app.classList.toggle("play", tab === "mine" && !!view.me);
  app.replaceChildren(h("div.spread", {}, back(() => live() ? ask("O jogo fica parado até você voltar.", "Sair", leave) : leave()), castButton()),
    ...{ game: gameTab, mine: mineTab, cards: cardsTab, room: roomTab }[tab]().flat().filter(Boolean));
}

const live = () => view.game && !view.game.over;
/** Todos os prêmios já saíram. */
const done = (g) => g.prizes.every((p) => p.winners.length);
let shown = 0;

/** A última bola e as anteriores. */
function now(g) {
  const last = g.drawn.slice(-6).reverse();
  const fresh = g.drawn.length > shown;
  shown = g.drawn.length;
  return h("div.now", {}, last.length ? ball(g.mode, last[0], `huge${fresh ? ".fresh" : ""}`) : h("p", {}, "Nenhuma bola ainda."),
    last.length > 0 && h("div.stack", {}, h("div.last", {}, last.slice(1, 5).map((n) => ball(g.mode, n))), h("p", {}, tally(g))));
}
/** O botão que faz o jogo andar. Com o globo de verdade, só serve para continuar depois de uma conferência. */
const next = (g) => done(g) ? h("button.go", { onclick: () => { send("end"); tab = "game"; draw(); scrollTo(0, 0); } }, "Próxima partida")
  : g.paused ? h("button.go", { onclick: () => send("pause", { on: false }) }, "Continuar")
  : g.auto ? h("button.go", { onclick: () => send("pause", { on: true }) }, "Pausar")
    : !g.globe && h("button.go", { onclick: () => send("draw") }, "Sortear bola");

/** O anfitrião também joga. As regras são as dos convidados. */
function mineTab() {
  const { me, game: g } = view;
  if (!me) {
    const name = h("input", { type: "text", maxlength: 24, value: prefs.name ?? "", autocomplete: "given-name", required: true });
    return [h("h1", {}, "Minha cartela"), h("p", {}, "Você também pode jogar enquanto comanda. Sua cartela segue as mesmas regras das outras."),
      h("form.stack", {
        onsubmit(e) { e.preventDefault(); name.blur(); keep({ name: name.value.trim() }); send("play", { name: prefs.name }); },
      }, h("label.field", {}, "Seu nome no jogo", name), h("button.go", {}, "Quero jogar"))];
  }
  const started = live() && g.drawn.length > 0;
  return [
    h("h2", {}, headline(g)),
    live() && now(g),
    live() && h("div.row", {}, next(g)),
    me.out && h("div.alert", { role: "status" }, live() ? "Você está de fora desta partida, mas segue no comando." : "Você vai pular a próxima partida, mas segue no comando."),
    ...(me.out ? [] : me.cards).map((c) => mine().card(c, g)),
    h("div.row", {},
      !started && !me.out && h("button", { onclick: () => send("swap") }, "Trocar cartela"),
      h("button", { onclick: () => send("sit_out", { on: !me.out }) }, me.out ? "Voltar a jogar" : live() ? "Ficar de fora desta partida" : "Pular a próxima partida"),
      !started && h("button", { onclick: () => send("play", { name: null }) }, "Só comandar")),
  ];
}

/** Muda o sorteio no meio da partida e guarda para a próxima. */
const automatic = (auto, interval) => { keep({ auto, interval }); send("auto", { on: auto, interval }); };

function gameTab() {
  const g = view.game;
  if (!live()) return setup(g);
  const waiting = !g.drawn.length;
  return [
    h("h1", {}, headline(g)),
    now(g),
    h("div.row", {}, next(g),
      h("button", { onclick: () => { tab = "cards"; draw(); } }, "Conferir cartela")),
    g.check?.ok && h("p", {}, "Mais alguém fechou nesta bola? Confira antes de continuar: o prêmio é dividido."),
    !g.globe && !waiting && h("div.stack", {},
      h("label.check", {}, h("input", { type: "checkbox", checked: g.auto, onchange: (e) => { e.target.blur(); automatic(e.target.checked, g.interval); } }), `Sorteio automático, a cada ${g.interval} s`),
      g.auto && interval(g.interval, (interval) => automatic(true, interval))),
    (g.globe || !waiting) && h("div.stack", {}, g.globe && h("p", {}, "Toque no número que saiu no globo."),
      board(g, g.globe ? (n, on) => h(`button${on ? ".on" : ""}`, { disabled: on || g.paused, onclick: () => send("mark", { n }) }, String(n)) : undefined)),
    ...(waiting ? [h("p", {}, "Ainda dá para mudar tudo, até sair a primeira bola."), ...settings()] : []),
    h("div.row", {},
      g.globe && h("button", { disabled: !g.drawn.length, onclick: () => ask("Desfazer a última bola?", "Desfazer", () => send("undo")) }, "Desfazer bola"),
      !done(g) && h("button", { onclick: () => ask("Encerrar esta partida?", "Encerrar", () => send("end")) }, "Encerrar partida")),
  ];
}

function interval(value, change) {
  const text = h("span", {}, `${value} segundos entre as bolas`);
  return h("label.field", {}, text, h("input", {
    type: "range", min: 3, max: 30, value,
    oninput: (e) => (text.textContent = `${e.target.value} segundos entre as bolas`),
    onchange: (e) => { e.target.blur(); change(+e.target.value); },
  }));
}

/** Os prêmios da próxima partida. A cartela cheia vem com todos os outros; sem ela, vale o que o anfitrião deixou marcado. */
function prizes() {
  const others = prefs.mode === "75" ? ["line"] : ["line", "two_lines"];
  const kept = prefs[`prizes${prefs.mode}`] ?? [...others, "full"];
  const full = kept.includes("full"), some = others.filter((p) => kept.includes(p));
  return { full, others, chosen: full || !some.length ? others : some, diagonal: full || prefs.diagonal };
}
function start() {
  const { full, chosen, diagonal } = prizes();
  send("new_game", { mode: prefs.mode, prizes: full ? [...chosen, "full"] : chosen, auto: prefs.auto, interval: prefs.interval, globe: prefs.globe, diagonal, mark: prefs.mark, call: prefs.call });
}

/** O fim de uma partida e o começo da próxima. */
function setup(over) {
  const winners = over?.prizes.flatMap((p) => p.winners.map((w) => h("li", {}, PRIZES[p.prize], h("b", {}, w.name))));
  return [
    h("h1", {}, over ? "Fim da partida" : "Nova partida"),
    winners?.length > 0 && h("ul.people", {}, winners),
    ...settings(),
    h("button.go", { onclick: () => { shown = 0; start(); } }, "Começar"),
  ];
}

/** O que vale na partida: a próxima, ou a que já começou mas ainda não tem bola. */
function settings() {
  const { full, others, chosen, diagonal } = prizes();
  const key = `prizes${prefs.mode}`, kept = prefs[key] ?? [...others, "full"];
  /** Liga ou desliga um prêmio sem esquecer os outros. */
  const turn = (p) => (e) => set({ [key]: e.target.checked ? [...kept, p] : kept.filter((x) => x !== p) });
  const check = (name, checked, disabled, onchange) => h("label.check", {}, h("input", { type: "checkbox", checked, disabled, onchange }), name);
  const set = (change) => {
    document.activeElement?.blur();
    keep(change);
    // A tela pode estar atrasada em relação ao jogo: pergunta ao motor.
    view = call("view");
    if (live() && !view.game.drawn.length) start();
    draw();
  };
  return [
    h("div.segment", {}, ["75", "90"].map((m) => h("button", { "aria-pressed": String(prefs.mode === m), onclick: () => prefs.mode === m || set({ mode: m }) }, `${m} bolas`))),
    h("div", {}, h("h2", {}, "Prêmios"),
      // Sempre sobra ao menos um prêmio.
      h("div.row", {}, others.map((p) => check(p === "line" && prefs.mode === "75" ? "Linha ou coluna" : PRIZES[p], chosen.includes(p), full || (chosen.length === 1 && chosen[0] === p), turn(p))),
        prefs.mode === "75" && check("Diagonal", diagonal, full, (e) => set({ diagonal: e.target.checked }))),
      check(PRIZES.full, full, false, turn("full"))),
    h("div", {}, h("h2", {}, "Cartelas nos celulares"),
      check("Marcar sozinho", prefs.mark, false, (e) => set({ mark: e.target.checked })),
      check("Bingo automático", prefs.call, false, (e) => set({ call: e.target.checked })),
      h("p", {}, prefs.call ? "O app avisa quem ganhou assim que a cartela fecha. As de papel você ainda confere." : "Quem fechar toca em “Bingo!” antes da próxima bola.")),
    h("div.stack", {},
      h("h2", {}, "Sorteio"),
      h("div.segment", {}, [[false, "O app sorteia"], [true, "Globo de verdade"]].map(([globe, name]) =>
        h("button", { "aria-pressed": String(prefs.globe === globe), onclick: () => prefs.globe === globe || set({ globe }) }, name))),
      h("p", {}, prefs.globe ? "Você toca em cada número que sair do globo. Não dá para mudar depois da primeira bola."
        : "Ninguém escolhe os números, nem você. Não dá para mudar depois da primeira bola."),
      !prefs.globe && h("label.check", {}, h("input", { type: "checkbox", checked: prefs.auto, onchange: (e) => set({ auto: e.target.checked }) }), "Automático"),
      !prefs.globe && prefs.auto && interval(prefs.interval, (interval) => set({ interval }))),
    voicePicker(),
  ];
}

const PHONETIC = { brazilian: "G de gato", phonetic: "Golf (internacional)" };
const phonetic = () => prefs.voice in PHONETIC;
const voicePicker = () => h("section.stack", {}, h("h2", {}, "Voz"),
  voices({ letter: "Letra", [phonetic() ? prefs.voice : "brazilian"]: "Fonético", off: "Sem voz" }),
  phonetic() && prefs.mode === "75" && voices(PHONETIC),
  h("p", {}, prefs.voice === "off" ? "O app fica calado: quem canta as bolas é você."
    : prefs.mode === "90" ? "Com 90 bolas não há letra: a voz diz só o número."
      : prefs.voice === "letter" ? "Exemplo: “Letra B, número 12”."
        : prefs.voice === "phonetic" ? "Alfabeto da aviação: Bravo, Índia, November, Golf e Oscar."
          : "B de bola, I de igreja, N de navio, G de gato e O de ovo."));
const voices = (names) => h("div.segment", {}, Object.entries(names).map(([k, name]) => h("button", {
  "aria-pressed": String(prefs.voice === k),
  onclick: () => { if (k === "off") hush(); keep({ voice: k }); draw(); },
}, name)));

/** O símbolo que o Google usa para transmitir, cheio quando a TV está ligada ao jogo. */
function castIcon(on) {
  const icon = h("i.cast", { "aria-hidden": "true" });
  icon.innerHTML = `<svg viewBox="0 0 24 24" fill="currentColor"><path d="M1 18v3h3c0-1.660-1.340-3-3-3zm0-4v2c2.760 0 5 2.240 5 5h2c0-3.870-3.130-7-7-7zm0-4v2c4.970 0 9 4.030 9 9h2c0-6.080-4.930-11-11-11zM21 3H3c-1.100 0-2 .9-2 2v3h2V5h18v14h-7v2h7c1.100 0 2-.9 2-2V5c0-1.100-.9-2-2-2z"/>${on ? '<path d="M19 7H5v1.630c3.960 1.280 7.090 4.410 8.370 8.370H19V7z"/>' : ""}</svg>`;
  return icon;
}

function castButton() {
  if (!native) return null;
  return h("button.tv-pick", { onclick: () => native("cast") }, castIcon(cast.state === "on"),
    h("span", {}, cast.state === "on" ? `TV: ${cast.name}` : cast.state === "busy" ? "Conectando…" : "Mostrar na TV"));
}

function cardsTab() {
  if (!view.game) return [h("h1", {}, "Cartelas"), h("p", {}, "Comece uma partida para conferir cartelas."), printing()];
  const short = view.codes === "short";
  const code = h("input", { type: "text", placeholder: short ? "Exemplo: 14-407" : "Código da cartela", inputmode: short ? "numeric" : "text", autocapitalize: "characters", autocomplete: "off", maxlength: 11, "aria-label": "Código da cartela" });
  return [
    h("h1", {}, "Conferir cartela"),
    h("div.stack", {},
      canScan && h("button.go", { onclick: scanCard }, "Escanear o QR Code"),
      canScan && h("p", {}, "Para as cartelas impressas aqui. Pode deixar os marcadores."),
      native && h("button", { onclick: photo }, "Fotografar cartela"),
      native && h("p", {}, "Para qualquer outra cartela de papel. Tire os marcadores de cima dos números antes da foto."),
      h("button", { onclick: () => edit(blank(), 0) }, "Digitar os números")),
    h("form.row", {
      onsubmit(e) { e.preventDefault(); code.blur(); checking = { code: code.value }; send("look", checking); },
    }, h("div", { style: "flex:1 1 200px" }, code), h("button", {}, "Conferir código")),
    printing(),
  ];
}

async function scanCard() {
  const text = await scan().catch(() => toast("Sem acesso à câmera. Libere nos ajustes ou digite o código.", false));
  if (!text) return;
  checking = { code: text };
  send("look", checking);
}

const CODES = { short: ["Código curto", "Exemplo: 14-407. Fácil de digitar e de ditar."], long: ["Código longo", "Exemplo: 0000E-9SX02. Quase impossível de inventar."] };
function printing() {
  const mode = view.game?.mode ?? prefs.mode;
  const count = h("input", { type: "number", min: 1, max: 200, value: 12, "aria-label": "Quantidade de cartelas" });
  const playing = live() && view.game.drawn.length > 0;
  return h("section.stack", {}, h("h2", {}, "Imprimir cartelas"),
    h("div.segment", {}, Object.entries(CODES).map(([k, [name]]) => h("button", { "aria-pressed": String(view.codes === k), disabled: playing, onclick: () => send("codes", { codes: k }) }, name))),
    h("p", {}, CODES[view.codes][1], playing ? " Só muda entre as partidas." : " Vale para a sala toda: cartela com o outro código é recusada."),
    h("form.row", { onsubmit(e) { e.preventDefault(); count.blur(); send("print", { mode, count: +count.value }); } },
      h("div", { style: "flex:0 1 110px" }, count), h("button", {}, `Imprimir para ${mode} bolas`)));
}

function roomTab() {
  const url = invite();
  const per = [1, 2, 3, 4, 6];
  return [
    h("h1", {}, "Sala"),
    url ? invitePanel(url, view.number, native)
      : h("p", {}, "Sem orquestrador, só dá para jogar com cartelas de papel e a TV."),
    h("section", {}, h("h2", {}, "Conexões"), h("ul.people", {},
      h("li", {}, `${view.me?.name ?? "Você"} (anfitrião)`, h(`span.link.${view.relay ? "direct" : "off"}`, {}, view.relay ? "Ligado" : "Desligado")),
      view.people.map((p) => h("li", {}, p.name + (p.out ? " (de fora)" : ""), h(`span.link.${p.link.path}`, {}, linkText(p.link) + (p.link.path === "relay" && p.link.trying ? " · tentando direta" : "")))),
      !view.people.length && h("li", {}, h("p", {}, "Ninguém entrou ainda.")))),
    h("section.stack", {}, h("h2", {}, "Cartelas por jogador"),
      h("div.segment", {}, per.map((n) => h("button", { "aria-pressed": String(view.per_player === n), onclick: () => send("cards_per_player", { n }) }, String(n))))),
    voicePicker(),
  ];
}

const leave = () => (location.href = "./");

// ---- conferência ----

let checking;
function dialog(...kids) {
  $("dialog")?.close();
  const box = h("dialog", { onclose: () => box.remove() }, h("div.stack", {}, ...kids));
  document.body.append(box);
  box.showModal();
  return box;
}
const close = () => $("dialog")?.close();

function ask(text, yes, then) {
  dialog(h("h2", {}, text), h("div.row", {}, h("button", { onclick: close }, "Voltar"), h("button.go", { onclick: () => { close(); then(); } }, yes)));
}

async function photo() {
  const passes = await native("photo").catch((e) => toast(String(e.message ?? e), false));
  if (passes) send("photo", { passes });
}

const blank = () => view.game.mode === "75"
  ? Array.from({ length: 5 }, (_, r) => Array.from({ length: 5 }, (_, c) => (r === 2 && c === 2 ? 0 : UNKNOWN)))
  : Array.from({ length: 3 }, () => Array(9).fill(0));

/** Mostra o que foi lido para o anfitrião corrigir; o que ficou em branco conta como não sorteado. */
function edit(grid, unread) {
  const { mode } = view.game;
  const free = (r, c) => mode === "75" && r === 2 && c === 2;
  const cells = grid.map((row, r) => row.map((n, c) => free(r, c) ? null : h(`input${n === UNKNOWN && unread ? ".unread" : ""}`, {
    type: "text", inputmode: "numeric", maxlength: 2, value: n === UNKNOWN || n === 0 ? "" : n,
    "aria-label": `Linha ${r + 1}, coluna ${mode === "75" ? LETTERS[c] : c + 1}`,
    oninput(e) {
      const v = +e.target.value;
      e.target.classList.toggle("bad", !!e.target.value && !(v >= 1 && v <= +mode && columnOf(mode, v) === c));
    },
  })));
  const columns = `grid-template-columns:repeat(${grid[0].length},1fr)`;
  dialog(
    h("h2", {}, "Confira os números"),
    unread > 0 && h("p", {}, unread === 1 ? "Não consegui ler 1 casa. Preencha a que está em amarelo." : `Não consegui ler ${unread} casas. Preencha as que estão em amarelo.`),
    h("div.edit", { style: columns }, mode === "75" && [...LETTERS].map((l, i) => h("b", { style: `text-align:center;color:var(--c${i})` }, l)),
      cells.flat().map((c) => c ?? h("span"))),
    h("div.row", {}, h("button", { onclick: close }, "Cancelar"), h("button.go", {
      onclick() {
        checking = { grid: cells.map((row) => row.map((c) => (c === null ? 0 : +c.value || (mode === "75" ? UNKNOWN : 0)))) };
        send("look", checking);
      },
    }, "Conferir")));
}

function result(check) {
  const what = check.prize ? PRIZES[check.prize] : null;
  if (!check.ok) {
    const missing = check.missing.map((n) => (n === UNKNOWN ? "uma casa sem número" : n));
    return dialog(h("h2", {}, what ? `Ainda não fechou: ${what}` : "Não há prêmio em disputa"),
      missing.length > 0 && h("p", {}, `Falta ${missing.join(", ")}.`), h("button", { onclick: close }, "Fechar"));
  }
  const name = h("input", { type: "text", maxlength: 24, placeholder: "Nome de quem ganhou", "aria-label": "Nome de quem ganhou" });
  dialog(h("h2", {}, `Fechou: ${what}!`), h("form.stack", {
    onsubmit(e) { e.preventDefault(); close(); send("award", { ...checking, name: name.value }); tab = "game"; draw(); },
  }, name, h("button.go", {}, "Dar o prêmio")));
}

// ---- impressão ----

function print(cards) {
  const { mode } = cards[0];
  const sheet = $("#sheet");
  sheet.className = `m${mode}`;
  sheet.replaceChildren(...cards.map((c) => h("div.paper", {}, h("table", {},
    mode === "75" && h("thead", {}, h("tr", {}, [...LETTERS].map((l) => h("th", {}, l)))),
    h("tbody", {}, c.grid.map((row) => h("tr", {}, row.map((n) => (n ? h("td", {}, String(n)) : h("td.void", {}, "")))))),
  ), h("div.id", {}, qr(c.qr, "QR Code da cartela"), h("p", {}, c.code)))));
  native ? native("print") : window.print();
}

await session.start({ fn: "host", name: "Anfitrião" });
// A TV pode já estar ligada: o app reabriu, ou o anfitrião voltou da página inicial.
if (native) onTv(await native("casting"));
