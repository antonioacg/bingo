// Ponte com o app do iPhone. No navegador, `native` não existe e as funções do aparelho somem da tela.
import { expiry, pass } from "./engine.js";

const bridge = window.webkit?.messageHandlers?.bingo;
export const native = bridge && ((cmd, args = {}) => bridge.postMessage({ cmd, ...args }));
/** Onde ficam a sala e as preferências. */
export const store = native
  ? { get: (key) => native("load", { key }), set: (key, value) => native("save", { key, value }) }
  : { get: async (k) => localStorage.getItem(k), set: async (k, v) => localStorage.setItem(k, v) };
/** O orquestrador que vem com o app; no navegador é quem entregou a página. */
export const home = native ? await native("server") : location.origin;

const sockets = new Map();
let opened = 0;
/** Quem abre as conexões com o passe do endereço que `address()` der. A página não pode mandar o cabeçalho
 * que a entrada pede: no app quem conecta é ele, e no navegador o passe vai em um cookie. */
export const opener = (address) => (url) => {
  const token = pass(address());
  if (!native && token) document.cookie = `bingo_guest=${token}; path=/; max-age=${Math.floor((expiry(address()) - Date.now()) / 1000)}; samesite=lax${location.protocol === "https:" ? "; secure" : ""}`;
  if (!native || !token) return new WebSocket(url);
  const id = ++opened;
  const ws = { readyState: 0, send: (d) => native("socket_send", { id, d }), close: () => native("socket_close", { id }) };
  sockets.set(id, ({ d }) => {
    if (d != null) return (ws.readyState = 1), ws.onmessage?.({ data: d });
    ws.readyState = 3;
    sockets.delete(id);
    ws.onclose?.();
  });
  native("socket", { id, url, token });
  return ws;
};
/** O app avisa a página chamando `window.native`. */
if (native) window.native = (event) => sockets.get(event.socket?.id)?.(event.socket);
