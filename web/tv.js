// Página da TV, em três usos:
//   tv.html#sala     em qualquer navegador de TV
//   /tv              no Chromecast, com registro no Google; o iPhone manda cada mudança direto, pela rede da casa
//   tv.html?image    dentro do app do iPhone, que chama show() e fotografa o painel
import { Session, here, load } from "./engine.js";
import { panel } from "./panel.js";
import { $ } from "./ui.js";

const CHANNEL = "urn:x-cast:app.bingo";
const SDK = "https://www.gstatic.com/cast/sdk/libs/caf_receiver/v3/cast_receiver_framework.js";
await load();

let last = "";
function show(view, invite) {
  // Só redesenha quando algo visível muda: a TV é lenta e os pings mudam a latência o tempo todo.
  const key = JSON.stringify([view.game, invite, view.number, view.people?.map((p) => p.link.path)]);
  if (key === last) return false;
  last = key;
  $("#app").replaceChildren(panel(view, invite));
  return true;
}

let video, rest;
/** A TV liga o protetor de tela sobre uma imagem parada, mas não sobre um vídeo em tela cheia. O nosso é só o
 * fundo, em movimento lento. Sem novidade no jogo ele para, e a TV volta a cuidar da própria tela. */
function awake() {
  if (!video) {
    video = Object.assign(document.createElement("video"), { src: "tv.mp4", muted: true, loop: true, className: "backdrop" });
    document.body.prepend(video);
    document.body.classList.add("alive");
  }
  video.play().catch(() => {});
  clearTimeout(rest);
  rest = setTimeout(() => video.pause(), 20 * 60_000);
}
window.show = show;
show({ game: null });

if (location.hash.length > 1) {
  const link = here();
  const session = new Session({ server: location.origin, on: { view: (v) => show(v, link) } });
  await session.start({ fn: "join", role: "tv", name: "TV", link });
} else if (location.search !== "?image") {
  await new Promise((ok, no) => document.head.append(Object.assign(document.createElement("script"), { src: SDK, onload: ok, onerror: no })));
  const context = cast.framework.CastReceiverContext.getInstance();
  context.addCustomMessageListener(CHANNEL, ({ data }) => show(data.view, data.invite) && awake());
  // O vídeo do fundo é nosso: a biblioteca não precisa dos tocadores dela.
  context.start({ disableIdleTimeout: true, skipPlayersLoad: true, customNamespaces: { [CHANNEL]: "JSON" } });
}
