// Página da TV, em três usos:
//   tv.html#sala     em qualquer navegador de TV
//   tv.html          como Custom Web Receiver do Cast; a sala chega pelo canal do Cast
//   tv.html?image    dentro do app do iPhone, que chama show() e fotografa o painel
import { Session, load } from "./engine.js";
import { panel } from "./panel.js";
import { $ } from "./ui.js";
import { announce } from "./voice.js";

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
window.show = show;
show({ game: null });

let session, joined, voice;
async function enter(message) {
  voice = message.voice;
  const { link } = message;
  if (link === joined) return;
  joined = link;
  clearInterval(session?.timer);
  let mode = "75";
  session = new Session({
    server: link.split("/#")[0],
    on: {
      view: (v) => ((mode = v.game?.mode ?? mode), show(v, link)),
      event: (e) => announce(e, e.mode ?? mode, voice),
    },
  });
  await session.start({ fn: "join", role: "tv", name: "TV", link });
}

if (location.hash.length > 1) enter({ link: `${location.origin}/${location.hash}`, voice: "off" });
else if (/CrKey|Web0S.*Cast|AndroidTV/i.test(navigator.userAgent)) {
  await new Promise((ok, no) => document.head.append(Object.assign(document.createElement("script"), { src: SDK, onload: ok, onerror: no })));
  const context = cast.framework.CastReceiverContext.getInstance();
  context.addCustomMessageListener(CHANNEL, (e) => enter(e.data));
  context.start({ disableIdleTimeout: true, customNamespaces: { [CHANNEL]: "JSON" } });
}
