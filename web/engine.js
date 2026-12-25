// Liga o motor (bingo.wasm) ao mundo: relógio, WebSocket, WebRTC e armazenamento.
// Nenhuma regra do jogo ou da rede mora aqui.
const ICE = [{ urls: ["stun:stun.cloudflare.com:3478", "stun:stun.l.google.com:19302"] }];

let wasm;
export async function load() {
  const { instance } = await WebAssembly.instantiate(await (await fetch("bingo.wasm")).arrayBuffer());
  wasm = instance.exports;
}

export function call(fn, args = {}) {
  const input = new TextEncoder().encode(JSON.stringify({ fn, ...args }));
  const at = wasm.bingo_alloc(input.length);
  new Uint8Array(wasm.memory.buffer, at, input.length).set(input);
  const out = wasm.bingo_call(at, input.length);
  const size = new DataView(wasm.memory.buffer).getUint32(out, true);
  const text = new TextDecoder().decode(new Uint8Array(wasm.memory.buffer, out + 4, size));
  wasm.bingo_free(out);
  const result = JSON.parse(text);
  if (result?.error) throw new Error(result.error);
  return result;
}

export const seed = () =>
  btoa(String.fromCharCode(...crypto.getRandomValues(new Uint8Array(32)))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=/g, "");

/** O passe com prazo de um endereço `https://…/enter#sala?t=passe`, ou `""`. Dentro de casa não há passe. */
export const pass = (url) => url?.split("?t=")[1] ?? "";
/** Quando o passe vence, em milissegundos. Passe ilegível já nasce vencido; sem passe, não há prazo. */
export function expiry(url) {
  try {
    return JSON.parse(atob(pass(url).split(".")[1].replace(/-/g, "+").replace(/_/g, "/"))).exp * 1000;
  } catch {
    return pass(url) ? 0 : Infinity;
  }
}
/** Um caminho no orquestrador. */
export function at(server, path) {
  const u = new URL(server);
  return u.origin + u.pathname.replace(/\/(enter)?$/, "") + path;
}
/** O link de uma sala. Com passe, passa antes por `/enter`, a página da entrada que o troca por um cookie. */
export const roomLink = (server, fragment) =>
  pass(server) ? `${at(server, "/enter")}#${fragment}?t=${pass(server)}` : `${at(server, "/")}#${fragment}`;
/** O link desta página, para repassar. */
export const here = (server = location.origin) => roomLink(server + location.hash, location.hash.slice(1).split("?")[0]);

/** Troca o número da sala pelo convite (a parte do link depois do `#`), `null` se o número não vale ou "closed" se houve palpites demais. */
export async function invitation(server, number) {
  // Muita gente digitando ao mesmo tempo entra em pequenos grupos.
  for (const until = Date.now() + 30_000; Date.now() < until; ) {
    const invite = await knock(server, number);
    if (invite !== "busy") return invite;
    await new Promise((ok) => setTimeout(ok, 300 + Math.random() * 700));
  }
  return null;
}
function knock(server, number) {
  const first = call("knock", { number, seed: seed() });
  if (!first) return null;
  return new Promise((done) => {
    const ws = new WebSocket(at(server, `/number/${first.slot}`).replace(/^http/, "ws"));
    const end = (invite) => (clearTimeout(timer), done(invite), setTimeout(() => ws.close(), 200));
    const timer = setTimeout(() => end(null), 10_000);
    ws.onopen = () => ws.send(first.d);
    ws.onclose = ws.onerror = () => end(null);
    ws.onmessage = (e) => {
      if (e.data.startsWith("{")) return end(JSON.parse(e.data).t === "busy" ? "busy" : null);
      if (e.data === "closed") return end("closed");
      const entered = call("enter", { reply: e.data });
      if (entered) ws.send(entered.d);
      end(entered?.fragment ?? null);
    };
  });
}

const localStore = { get: async (k) => localStorage.getItem(k), set: async (k, v) => localStorage.setItem(k, v) };

/** Um participante ligado à sala. Avisa por `on.view`, `on.event`, `on.notice`, `on.scanned`, `on.looked` e `on.print`. */
export class Session {
  constructor({ server, key, on, store = localStore, open = (url) => new WebSocket(url), rtc = !!globalThis.RTCPeerConnection }) {
    Object.assign(this, { server, key, on, store, open, rtc, links: new Map(), delay: 500 });
  }

  /** `create` descreve o participante novo; se houver um salvo para esta chave, ele volta no lugar. */
  async start(create) {
    const common = { seed: seed(), rtc: this.rtc, now: Date.now() };
    const saved = this.key && (await this.store.get(this.key));
    let made = saved ? call("restore", { ...common, saved }) : { ok: false };
    if (!made.ok) made = call(create.fn, { ...common, ...create });
    if (!made.ok) return false;
    this.room = made.room;
    this.save();
    this.timer = setInterval(() => this.input("tick"), 250);
    addEventListener("online", () => this.wake());
    document.addEventListener("visibilitychange", () => document.hidden || this.wake());
    this.connect();
    this.draw();
    return true;
  }

  input(op, args = {}) {
    for (const o of call("in", { now: Date.now(), op, ...args }) ?? []) this[o.do]?.(o);
  }
  save() {
    if (this.key) this.store.set(this.key, call("save"));
  }
  view() {
    this.redraw ??= setTimeout(() => this.draw(), 16);
  }
  draw() {
    this.redraw = undefined;
    this.on.view?.(call("view"));
  }
  event(o) { this.on.event?.(o.event); }
  notice(o) { this.on.notice?.(o.text, o.ok); }
  scanned(o) { this.on.scanned?.(o); }
  looked(o) { this.on.looked?.(o.check); }
  print(o) { this.on.print?.(o.cards); }

  // ---- relay ----

  connect() {
    clearTimeout(this.again);
    if (!this.server) return;
    const ws = this.open(at(this.server, `/room/${this.room}`).replace(/^http/, "ws"));
    this.ws = ws;
    ws.onmessage = (e) => {
      if (this.ws !== ws) return;
      if (e.data.includes('"t":"ready"')) this.delay = 500;
      this.input("relay_msg", { d: e.data });
    };
    ws.onclose = () => {
      if (this.ws !== ws) return;
      this.ws = undefined;
      this.input("relay_down");
      this.again = setTimeout(() => this.connect(), this.delay * (0.7 + Math.random() * 0.6));
      this.delay = Math.min(this.delay * 2, 8000);
    };
  }
  relay_send(o) {
    if (this.ws?.readyState === 1) this.ws.send(o.d);
  }
  relay_reset() {
    const ws = this.ws;
    this.ws = undefined;
    ws?.close();
    this.connect();
  }
  use(server) {
    this.server = server;
    this.input("relay_down");
    this.relay_reset();
  }
  /** Rede nova ou volta do segundo plano. */
  wake() {
    if (!this.ws) this.connect();
    this.input("wake");
  }

  // ---- conexão direta ----

  rtc_start({ peer, sess, offer }) {
    const pc = new RTCPeerConnection({ iceServers: ICE });
    const link = { pc, sess, early: [], work: Promise.resolve() };
    this.links.set(`${peer}/${sess}`, link);
    const signal = (data) => this.input("rtc_signal", { peer, sess, data });
    const lost = () => this.input("rtc_closed", { peer, sess });
    const use = (dc) => {
      link.dc = dc;
      dc.onopen = () => this.input("rtc_open", { peer, sess });
      dc.onmessage = (e) => this.input("rtc_msg", { peer, sess, d: e.data });
      dc.onclose = lost;
    };
    pc.onicecandidate = (e) => e.candidate && signal({ type: "ice", ice: e.candidate.toJSON() });
    pc.onconnectionstatechange = () => pc.connectionState === "failed" && lost();
    pc.ondatachannel = (e) => use(e.channel);
    if (offer) {
      use(pc.createDataChannel("bingo"));
      this.step(link, lost, async () => {
        await pc.setLocalDescription(await pc.createOffer());
        signal({ type: "offer", sdp: pc.localDescription.sdp });
      });
    }
  }
  /** Um passo por vez em cada conexão, na ordem em que chegaram. */
  step(link, lost, work) {
    link.work = link.work.then(work).catch(() => link.pc.signalingState === "closed" || lost());
  }
  rtc_signal({ peer, sess, data }) {
    const link = this.links.get(`${peer}/${sess}`);
    if (!link) return;
    const { pc } = link;
    this.step(link, () => this.input("rtc_closed", { peer, sess }), async () => {
      if (data.type === "ice") {
        if (!pc.remoteDescription) return void link.early.push(data.ice);
        return pc.addIceCandidate(data.ice).catch(() => {});
      }
      await pc.setRemoteDescription({ type: data.type, sdp: data.sdp });
      for (const ice of link.early.splice(0)) await pc.addIceCandidate(ice).catch(() => {});
      if (data.type === "offer") {
        await pc.setLocalDescription(await pc.createAnswer());
        this.input("rtc_signal", { peer, sess, data: { type: "answer", sdp: pc.localDescription.sdp } });
      }
    });
  }
  rtc_send({ peer, sess, d }) {
    const dc = this.links.get(`${peer}/${sess}`)?.dc;
    if (dc?.readyState === "open") dc.send(d);
  }
  rtc_close({ peer, sess }) {
    const link = this.links.get(`${peer}/${sess}`);
    this.links.delete(`${peer}/${sess}`);
    // Fora desta chamada: fechar dispara eventos que voltam ao motor.
    if (link) setTimeout(() => link.pc.close());
  }
}
