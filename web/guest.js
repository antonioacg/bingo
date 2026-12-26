// A página inicial, também a do app, e a tela de quem joga. O convite abre direto a sala, sem instalar nada.
import { Session, call, expiry, here, invitation, load, pass } from "./engine.js";
import { memory, player } from "./card.js";
import { offerInstall, offline, renew } from "./install.js";
import { home, native, opener, store } from "./native.js";
import { canScan, scan } from "./scan.js";
import { $, back, ball, calmly, h, headline, invitePanel, linkText, stayAwake, tally, toast } from "./ui.js";

const app = $("#app");
const server = home;
const link = here(server);
await load();
const { room } = call("room", { link });
addEventListener("hashchange", () => location.reload());

let view, session, mine;

const nameField = () => h("input", { type: "text", maxlength: 24, value: memory.get("name", ""), autocomplete: "given-name", required: true });

/** O passe de quem comanda: o link da entrada sem sala nenhuma. Guarda e abre a sala da pessoa, que convida com ele. */
const hosting = (url) => new URL(url).hash.startsWith("#?t=");
async function host(url) {
  await store.set("prefs", JSON.stringify({ ...JSON.parse((await store.get("prefs")) ?? "{}"), server: url }));
  location.replace("host.html");
}

/** A página inicial, sem convite na mão: entra pelo número que aparece na TV ou comanda o jogo. */
function welcome() {
  renew();
  offline();
  // O celular pode ter fechado a página no meio do jogo.
  const last = memory.get("last");
  const recent = last && Date.now() - last.at < 12 * 3_600_000;
  const name = nameField();
  const number = h("input", { type: "text", inputmode: "numeric", autocomplete: "off", maxlength: 9, placeholder: "0000 0000", required: true });
  const go = h("button.go", {}, "Entrar na sala");
  const follow = async () => {
    const text = await scan().catch(() => toast("Sem acesso à câmera. Libere nos ajustes ou digite o número da sala.", false));
    if (!text) return;
    if (!URL.canParse(text) || !(hosting(text) || call("room", { link: text }).room)) return toast("Esse QR Code não é de uma sala do Bingo.", false);
    if (new URL(text).origin !== new URL(server).origin) return toast("Essa sala é de outro endereço. Abra o QR Code com a câmera do celular.", false);
    if (expiry(text) < Date.now()) return toast("O prazo desse QR Code acabou. Peça outro.", false);
    if (native && hosting(text)) return host(text);
    if (name.value.trim()) {
      memory.set("name", name.value.trim());
      memory.set("enter", true);
    }
    // No navegador, o link com passe tem de passar pela página da entrada.
    if (!native && pass(text)) location.href = text;
    else location.hash = new URL(text).hash;
  };
  app.replaceChildren(
    h("h1", {}, "Bingo"),
    recent ? h("button.go", { onclick: () => (location.hash = last.hash) }, "Voltar à última sala") : "",
    h("section.stack", {}, h("h2", {}, "Comandar o jogo"),
      h("p", {}, "Você sorteia as bolas e convida quem vai jogar."),
      h("a.button.go", { href: "host.html" }, "Abrir minha sala")),
    h("section.stack", {}, h("h2", {}, "Entrar em uma sala"),
      canScan ? h("button.go", { onclick: follow }, "Escanear o QR Code") : ""),
    h("form.stack", {
      async onsubmit(e) {
        e.preventDefault();
        go.disabled = true;
        const invite = await invitation(server, number.value);
        go.disabled = false;
        if (invite === "closed") return toast("Muita gente errou o número. Espere um pouco ou use o QR Code.", false);
        if (!invite) return toast("Não achei essa sala. Confira o número na TV.", false);
        memory.set("name", name.value.trim());
        memory.set("enter", true);
        location.hash = invite;
      },
    }, h("p", {}, canScan ? "Ou digite o número que aparece na TV:" : "Digite o número que aparece na TV:"),
    h("label.field", {}, "Número da sala", number), h("label.field", {}, "Seu nome", name), go));
  offerInstall();
}

function askName() {
  const name = nameField();
  app.replaceChildren(
    // O app reabre onde estava: sem isto, não haveria como sair daqui.
    native ? back(() => (location.href = location.pathname)) : "",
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
  memory.set("last", { hash: location.hash.slice(1), at: Date.now() });
  stayAwake();
  mine = player(room, (code) => session.input("claim", { code }), () => session.view());
  session = new Session({
    server,
    open: native && opener(() => (expiry(link) < Date.now() ? server : link)),
    key: `bingo/room/${room}`,
    on: { view: calmly(draw), notice: toast, event: (e) => e.k === "ball" && navigator.vibrate?.(60) },
  });
  await session.start({ fn: "join", role: "guest", name, link });
}

function draw(v) {
  const before = view?.game?.drawn.length ?? 0;
  view = v;
  const { game } = v;
  const drawn = game?.drawn ?? [];
  const last = drawn.slice(-6).reverse();
  const started = game && !game.over && drawn.length > 0;
  const live = game && !game.over && game.prizes.some((p) => !p.winners.length);
  const focus = document.activeElement?.dataset?.key;
  app.classList.add("play");
  app.replaceChildren(...[
    h("div.spread", {}, back(() => popup(() => [h("h2", {}, "Sair da sala?"), h("p", {}, "Sua cartela fica guardada se você voltar."), h("button.go", { onclick: () => (location.href = location.pathname) }, "Sair")])),
      h("button.plain", { onclick: details }, h(`span.link.${v.host.path}`, {}, v.host.path === "off" ? "Sem conexão" : v.name))),
    h("h2", {}, headline(game)),
    v.host.path === "off" && h("div.alert", { role: "status" }, Date.now() > expiry(link)
      ? "O prazo deste convite acabou. Peça um link novo." : v.relay
      ? "O anfitrião saiu ou bloqueou o celular. O jogo continua quando ele voltar."
      : "Sem internet. Tentando reconectar…"),
    last.length > 0 && h("div.now", {}, ball(game.mode, last[0], `huge${drawn.length > before ? ".fresh" : ""}`),
      h("div.stack", {}, h("div.last", {}, last.slice(1, 5).map((n) => ball(game.mode, n))), h("p", {}, tally(game)))),
    v.out && h("div.alert", { role: "status" }, live ? "Você está de fora desta partida. Na próxima você volta automaticamente." : "Você vai pular a próxima partida. Na seguinte você volta automaticamente."),
    v.out && h("button.go", { onclick: () => session.input("sit_out", { on: false }) }, "Voltar a jogar"),
    ...(v.out ? [] : v.cards).map((c) => mine.card(c, game, v.claiming)),
    v.cards.length === 0 && !v.out && h("p", {}, "Esperando o anfitrião mandar sua cartela."),
    h("div.row", {},
      h("button", { onclick: () => popup(() => [h("h2", {}, "Convidar alguém"), invitePanel(link, view.number, native)]) }, "Convidar"),
      !started && !v.out && v.cards.length > 0 && h("button", { onclick: () => session.input("swap") }, "Trocar cartela"),
      !v.out && v.cards.length > 0 && h("button", { onclick: () => session.input("sit_out", { on: true }) }, live ? "Ficar de fora desta partida" : "Pular a próxima partida")),
  ].filter(Boolean));
  if (focus) $(`[data-key="${focus}"]`)?.focus();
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

if (hosting(link)) host(link);
else if (!room) welcome();
else if (localStorage.getItem(`bingo/room/${room}`) || memory.get("enter")) enter(memory.get("name", ""));
else askName();
