// Ponte com o app do iPhone. No navegador, `native` não existe e as funções do aparelho somem da tela.
const bridge = window.webkit?.messageHandlers?.bingo;
export const native = bridge && ((cmd, args = {}) => bridge.postMessage({ cmd, ...args }));
/** Onde ficam a sala e as preferências. */
export const store = native
  ? { get: (key) => native("load", { key }), set: (key, value) => native("save", { key, value }) }
  : { get: async (k) => localStorage.getItem(k), set: async (k, v) => localStorage.setItem(k, v) };
/** O orquestrador que vem com o app; no navegador é quem entregou a página. */
export const home = native ? await native("server") : location.origin;
