// O jogo de verdade: orquestrador, motor em WebAssembly e navegadores (Chromium e WebKit, o do iPhone).
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import net from "node:net";
import { tmpdir } from "node:os";
import { after, before, test } from "node:test";
import { chromium, devices, webkit } from "playwright";

const root = new URL("..", import.meta.url).pathname;
const shots = `${root}build/shots`;
let browsers;
before(async () => {
  mkdirSync(shots, { recursive: true });
  // O navegador esconde o endereço local atrás de um nome .local, que o WebKit do Linux não acha. Sem o endereço,
  // a conexão direta entre os dois só dava certo nas máquinas do GitHub cuja rede deixa voltar pelo endereço externo.
  browsers = { chromium: await chromium.launch({ args: ["--disable-features=WebRtcHideLocalIpsWithMdns"] }), webkit: await webkit.launch() };
});
const servers = new Set();
after(() => {
  for (const p of servers) p.kill("SIGKILL");
  return Promise.all(Object.values(browsers).map((b) => b.close()));
});

function serve(port = 0, web = `${root}web`) {
  const p = spawn(`${root}server/target/release/bingo-server`, [`127.0.0.1:${port}`, web]);
  servers.add(p);
  return new Promise((ok) => p.stdout.once("data", (d) => ok({ url: `http://${String(d).trim().split(" ").pop()}`, port: String(d).trim().split(":").pop(), stop: () => new Promise((r) => (p.once("exit", r), p.kill("SIGKILL"))) })));
}

/** `rtc: false` tira o WebRTC do navegador, para obrigar o relay. */
async function page(kind, url, { rtc = true, size = { width: 390, height: 844 } } = {}) {
  const context = await browsers[kind].newContext({ viewport: size, deviceScaleFactor: 2, hasTouch: kind === "webkit" });
  await context.addInitScript((rtc) => {
    window.sent = [];
    window.played = [];
    const play = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function () { window.played.push(this.src.split("/").pop()); return play.call(this); };
    const send = WebSocket.prototype.send;
    WebSocket.prototype.send = function (d) { window.sent.push(d); return send.call(this, d); };
    window.pcs = [];
    if (!rtc) return void delete window.RTCPeerConnection;
    window.RTCPeerConnection = class extends RTCPeerConnection { constructor(c) { super(window.blocked ? { ...c, iceTransportPolicy: "relay" } : c); window.pcs.push(this); } };
  }, rtc);
  const p = await context.newPage();
  p.setDefaultTimeout(15_000);
  p.touch = kind === "webkit";
  p.errors = [];
  p.on("pageerror", (e) => (p.errors.push(String(e)), console.error(kind, e.stack)));
  await p.goto(url);
  return p;
}
/** Toque no WebKit, como no celular: o clique de mouse do Playwright falha nele até numa página vazia. */
const press = (l) => (l.page().touch ? l.tap() : l.click());
const button = (p, name) => p.getByRole("button", { name, exact: true });

async function party({ rtc }) {
  const server = await serve();
  const host = await page("chromium", `${server.url}/host.html`, { rtc });
  await press(button(host, "Sala"));
  await host.getByText("Ligado").waitFor();
  const number = (await host.locator(".number").textContent()).trim();
  const link = `${server.url}/#${await host.evaluate(async () => (await import("./engine.js")).call("view").fragment)}`;
  const join = async (kind, name) => {
    const p = await page(kind, link, { rtc });
    await p.getByLabel("Seu nome").fill(name);
    // Só pede o nome.
    assert.equal(await p.locator("input").count(), 1);
    await press(button(p, "Entrar na sala"));
    await p.locator(".card").waitFor();
    return p;
  };
  const [bia, caio, tv] = await Promise.all([join("webkit", "Bia"), join("chromium", "Caio"), page("chromium", link.replace("/#", "/tv.html#"), { rtc, size: { width: 1280, height: 720 } })]);
  await host.locator(".people li").filter({ hasText: /^TV/ }).waitFor();
  return { server, host, bia, caio, tv, link, number, all: [host, bia, caio, tv] };
}
const column = (p, c) => p.locator(`.card tbody td:nth-child(${c + 1}) button`).allTextContents().then((t) => t.filter(Boolean).map(Number));
const mark = (host, n) => host.locator(".board").getByRole("button", { name: String(n), exact: true }).click();
/** Começa com o globo de verdade: é nele que se tocam os números. */
const globe = async (host, { alone = true } = {}) => {
  await press(button(host, "Globo de verdade"));
  if (!alone) await press(host.getByLabel("Marcar sozinho"));
  await press(button(host, "Começar"));
};
const winner = "Linha: Bia!";

test("partida completa só pelo relay, com impressão e conferência", { timeout: 60_000 }, async () => {
  const { server, host, bia, caio, tv, all } = await party({ rtc: false });
  await host.screenshot({ path: `${shots}/sala.png` });
  await tv.screenshot({ path: `${shots}/tv-convite.png` });
  await press(button(host, "Jogo"));
  await host.screenshot({ path: `${shots}/nova.png` });
  await globe(host, { alone: false });

  const nums = await column(bia, 0);
  for (const n of nums.slice(0, 4)) await mark(host, n);
  await bia.getByText("4 de 75 bolas").waitFor();
  await press(bia.locator(".card").getByRole("button", { name: `B ${nums[0]}`, exact: true }));
  await bia.locator(".bean").nth(1).waitFor();
  await press(button(bia, "Bingo!"));
  await bia.getByText(`Ainda falta o ${nums[4]}`).waitFor();
  await mark(host, nums[4]);
  await bia.getByText("5 de 75 bolas").waitFor();
  await press(button(bia, "Bingo!"));
  await Promise.all(all.map((p) => p.getByText(winner).first().waitFor()));
  await Promise.all([tv.screenshot({ path: `${shots}/tv-ganhou.png` }), bia.screenshot({ path: `${shots}/convidado.png` }), host.screenshot({ path: `${shots}/jogo.png`, fullPage: true })]);

  // Cartela impressa conferida pelo código e, depois, uma de papel digitada.
  await press(button(host, "Continuar"));
  await press(button(host, "Cartelas"));
  await host.evaluate(() => (window.print = () => (window.printed = true)));
  await press(button(host, "Imprimir para 75 bolas"));
  await host.waitForFunction(() => window.printed);
  assert.equal(await host.locator("#sheet .paper").count(), 12);
  const code = await host.locator("#sheet .paper p").first().textContent();
  await host.getByLabel("Código da cartela").fill(code);
  await press(button(host, "Conferir código"));
  await host.getByText("Ainda não fechou: Cartela cheia").waitFor();
  await press(button(host, "Fechar"));
  await press(button(host, "Digitar os números"));
  await host.getByLabel("Linha 1, coluna B").fill("16");
  assert.equal(await host.locator(".edit .bad").count(), 1);
  await host.locator("dialog").getByRole("button", { name: "Conferir" }).click();
  await host.getByText("coluna errada").waitFor();
  await host.screenshot({ path: `${shots}/conferir.png` });

  // O que passou pelo relay não revela nada do jogo.
  const wire = (await Promise.all(all.map((p) => p.evaluate(() => window.sent.join())))).join();
  assert.ok(wire.length > 5000);
  for (const secret of ["winners", "welcome", "events", code]) assert.ok(!wire.includes(secret));
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await server.stop();
});

test("migra para a direta, segue sem orquestrador e volta ao relay", { timeout: 120_000 }, async () => {
  const { server, host, bia, tv, all } = await party({ rtc: true });
  const line = (name) => host.locator(".people li").filter({ hasText: name }).locator(".link");
  // Se a primeira tentativa falhar, a segunda começa uns 25 s depois.
  await Promise.all(["Bia", "Caio", "TV"].map((n) => line(n).filter({ hasText: /^Direta/ }).waitFor({ timeout: 45_000 }))).catch(async (e) => {
    // Conta o que cada lado tentou.
    for (const [name, p] of [["host", host], ["bia", bia]]) console.error(name, await p.evaluate(async () => JSON.stringify(await Promise.all(window.pcs.map(async (pc) => ({
      state: [pc.connectionState, pc.iceConnectionState, pc.iceGatheringState, pc.signalingState],
      ice: [...(await pc.getStats()).values()].filter((s) => /candidate/.test(s.type)).map((s) => [s.type, s.candidateType ?? s.state, s.protocol]),
    }))))));
    throw e;
  });
  await host.screenshot({ path: `${shots}/conexoes.png` });

  // Orquestrador desligado: as diretas seguram o jogo.
  await server.stop();
  await host.getByText("Desligado").waitFor();
  await press(button(host, "Jogo"));
  await press(button(host, "Começar"));
  await press(button(host, "Sortear bola"));
  await Promise.all([bia, tv].map((p) => p.getByText("1 de 75 bolas").waitFor()));

  // Orquestrador de volta e diretas bloqueadas, como numa rede restrita: o relay assume.
  const again = await serve(server.port);
  await press(button(host, "Sala"));
  await host.getByText("Ligado").waitFor({ timeout: 20_000 });
  const block = (on) => Promise.all(all.map((p) => p.evaluate((on) => {
    window.blocked = on;
    if (on) window.pcs.forEach((pc) => pc.close());
  }, on)));
  await block(true);
  await line("Bia").filter({ hasText: /^Relay/ }).waitFor({ timeout: 12_000 });
  await press(button(host, "Jogo"));
  await press(button(host, "Sortear bola"));
  await bia.getByText("2 de 75 bolas").waitFor();
  // Rede liberada: tenta a direta de novo sozinho.
  await block(false);
  await press(button(host, "Sala"));
  await line("Bia").filter({ hasText: /^Direta/ }).waitFor({ timeout: 40_000 });
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await again.stop();
});

test("recarregar a página devolve a cartela, as marcas e o jogo", { timeout: 60_000 }, async () => {
  const { server, host, bia, tv, all } = await party({ rtc: false });
  await press(button(host, "Jogo"));
  await press(button(host, "90 bolas"));
  await globe(host, { alone: false });
  await bia.locator(".card.m90").waitFor();
  const cells = () => bia.locator(".card td button").allTextContents();
  const card = await cells();
  await mark(host, card.find((n) => +n > 9));
  await bia.getByText("1 de 90 bolas").waitFor();
  await press(bia.locator(".card").getByRole("button", { name: card.find((n) => +n > 9), exact: true }));
  await bia.reload();
  await bia.getByText("1 de 90 bolas").waitFor();
  assert.deepEqual(await cells(), card);
  assert.equal(await bia.locator(".bean").count(), 1);
  assert.equal(await bia.getByLabel("Seu nome").count(), 0);
  // O anfitrião também reabre a mesma sala e a mesma partida.
  await host.reload();
  await host.getByText("1 de 90 bolas").waitFor();
  await mark(host, 90);
  await bia.getByText("2 de 90 bolas").waitFor();
  await Promise.all([bia.screenshot({ path: `${shots}/convidado-90.png` }), host.screenshot({ path: `${shots}/jogo-90.png`, fullPage: true }), tv.screenshot({ path: `${shots}/tv-90.png` })]);
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await server.stop();
});

test("entrar pelo número da sala e convidar outra pessoa", { timeout: 60_000 }, async () => {
  const { server, bia, tv, number, link } = await party({ rtc: false });
  assert.match(number, /^\d{4} \d{4}$/);
  await tv.getByText(number).waitFor();
  await tv.screenshot({ path: `${shots}/tv-convite.png` });

  // Uma convidada passa o convite adiante, com o mesmo link e número.
  await press(button(bia, "Convidar"));
  await bia.getByText(number).waitFor();
  const href = await bia.getByRole("link", { name: "Mandar no WhatsApp" }).getAttribute("href");
  assert.ok(href.startsWith("whatsapp://send?text=") && decodeURIComponent(href).endsWith(link));
  await bia.screenshot({ path: `${shots}/convidar.png` });

  const duda = await page("webkit", server.url, { rtc: false });
  await duda.getByLabel("Seu nome").fill("Duda");
  const field = duda.getByLabel("Número da sala");
  await field.fill(number.slice(0, 8) + ((+number[8] + 1) % 10));
  await press(button(duda, "Entrar na sala"));
  await duda.getByText("Não achei essa sala").waitFor();
  await duda.screenshot({ path: `${shots}/numero.png` });
  await field.fill(number);
  await press(button(duda, "Entrar na sala"));
  await duda.locator(".card").waitFor();

  // Alguém chuta números: a entrada por ele fecha um pouco, e o link segue valendo.
  const late = await page("webkit", server.url, { rtc: false });
  await late.getByLabel("Seu nome").waitFor();
  await late.evaluate(async (wrong) => {
    const { invitation } = await import("./engine.js");
    for (let i = 0; i < 11; i++) await invitation(location.origin, wrong);
  }, number.slice(0, 8) + ((+number[8] + 1) % 10));
  await late.getByLabel("Seu nome").fill("Eva");
  await late.getByLabel("Número da sala").fill(number);
  await press(button(late, "Entrar na sala"));
  await late.getByText("Muita gente errou o número").waitFor();
  const eva = await page("webkit", link, { rtc: false });
  await eva.getByLabel("Seu nome").fill("Eva");
  await press(button(eva, "Entrar na sala"));
  await eva.locator(".card").waitFor();
  assert.deepEqual([...bia.errors, ...tv.errors, ...duda.errors, ...late.errors, ...eva.errors], []);
  await server.stop();
});

test("a voz fala a letra, o fonético ou nada, como o anfitrião escolher", { timeout: 60_000 }, async () => {
  const server = await serve();
  const host = await page("chromium", `${server.url}/host.html`, { rtc: false });
  const heard = () => host.evaluate(() => window.played.splice(0).filter((f) => f !== "silence.mp3"));
  const pick = async (name) => {
    await press(button(host, "Sala"));
    await press(button(host, name));
    await press(button(host, "Jogo"));
  };
  await globe(host);
  await mark(host, 12);
  await host.getByText("Nenhuma bola ainda.").waitFor({ state: "detached" });
  assert.deepEqual(await heard(), ["start.mp3", "75-12.mp3"]);
  await pick("Fonético");
  await mark(host, 20);
  await host.getByText("2 de 75 bolas").waitFor();
  assert.deepEqual(await heard(), ["75b-20.mp3"]);
  // Dentro do fonético dá para escolher o internacional.
  await pick("Golf (internacional)");
  await mark(host, 50);
  await host.getByText("3 de 75 bolas").waitFor();
  assert.deepEqual(await heard(), ["75f-50.mp3"]);
  await pick("Sem voz");
  await mark(host, 31);
  await host.getByText("4 de 75 bolas").waitFor();
  assert.deepEqual(await heard(), []);
  // A escolha fica guardada.
  await host.reload();
  await press(button(host, "Sala"));
  await host.getByText("quem canta as bolas é você").waitFor();
  await host.screenshot({ path: `${shots}/voz.png`, fullPage: true });
  assert.deepEqual(host.errors, []);
  // Todo áudio que a tela pode pedir existe.
  const files = [...Array(75)].flatMap((_, i) => [`75-${i + 1}`, `75f-${i + 1}`, `75b-${i + 1}`]).concat([...Array(90)].map((_, i) => `90-${i + 1}`), "start", "end", "won-line", "won-two_lines", "won-full", "not-yet");
  const missing = await Promise.all(files.map(async (f) => (await fetch(`${server.url}/voice/${f}.mp3`)).ok || f));
  assert.deepEqual(missing.filter((m) => m !== true), []);
  await server.stop();
});

test("um toque não se perde quando a tela muda debaixo do dedo", { timeout: 60_000 }, async () => {
  const { server, host, caio } = await party({ rtc: false });
  await press(button(host, "Jogo"));
  await globe(host, { alone: false });
  const [a, b] = await column(caio, 0);
  await mark(host, a);
  await caio.getByText("1 de 75 bolas").waitFor();
  await caio.locator(".card").getByRole("button", { name: `B ${a}`, exact: true }).hover();
  await caio.mouse.down();
  await mark(host, b);
  await caio.waitForTimeout(400);
  await caio.mouse.up();
  await caio.getByText("2 de 75 bolas").waitFor();
  assert.equal(await caio.locator(".bean").count(), 2);
  await server.stop();
});

test("duas pessoas ganham na mesma bola e dividem o prêmio", { timeout: 60_000 }, async () => {
  const { server, host, bia, caio, tv, all } = await party({ rtc: false });
  await press(button(host, "Jogo"));
  await press(button(host, "90 bolas"));
  await globe(host);
  await caio.locator(".card.m90").waitFor();
  const numbers = async (p) => (await p.locator(".card td button").allTextContents()).map(Number);
  // Caio troca de cartela até as duas terem um número em comum, que sai por último.
  const a = await numbers(bia);
  let last;
  while (!(last = (await numbers(caio)).find((n) => n && a.includes(n)))) {
    const code = await caio.locator(".card footer span").textContent();
    await press(button(caio, "Trocar cartela"));
    await caio.getByText(code).waitFor({ state: "detached" });
  }
  const row = async (p) => {
    for (const r of [0, 1, 2]) {
      const line = (await p.locator(`.card tbody tr:nth-child(${r + 1}) button`).allTextContents()).map(Number);
      if (line.includes(last)) return line.filter(Boolean);
    }
  };
  const need = new Set([...(await row(bia)), ...(await row(caio))]);
  need.delete(last);
  for (const n of [...need, last]) await mark(host, n);
  await Promise.all([bia, caio].map((p) => p.getByText(`${need.size + 1} de 90 bolas`).waitFor()));
  await press(button(bia, "Bingo!"));
  await host.getByText("Linha: Bia!").waitFor();
  await press(button(caio, "Bingo!"));
  await Promise.all(all.map((p) => p.getByText("Linha: Bia e Caio!").waitFor()));
  await tv.screenshot({ path: `${shots}/tv-empate.png` });
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await server.stop();
});

test("doze pessoas digitam o número ao mesmo tempo e todas entram", { timeout: 60_000 }, async () => {
  const server = await serve();
  const host = await page("chromium", `${server.url}/host.html`, { rtc: false });
  await press(button(host, "Sala"));
  const number = (await host.locator(".number").textContent()).trim();
  await Promise.all([..."ABCDEFGHIJKL"].map(async (name) => {
    const p = await page("chromium", server.url, { rtc: false });
    await p.getByLabel("Seu nome").fill(name);
    await p.getByLabel("Número da sala").fill(number);
    await press(button(p, "Entrar na sala"));
    await p.locator(".card").waitFor({ timeout: 25_000 });
  }));
  // Gente certa não gasta as tentativas: o número continua o mesmo.
  assert.equal((await host.locator(".number").textContent()).trim(), number);
  await server.stop();
});

test("um convidado fica de fora de uma partida e volta na seguinte", { timeout: 60_000 }, async () => {
  const { server, host, bia, all } = await party({ rtc: false });
  const line = host.locator(".people li").filter({ hasText: "Bia" });
  await press(button(bia, "Pular a próxima partida"));
  await line.filter({ hasText: "de fora" }).waitFor();
  await press(button(host, "Jogo"));
  await press(button(host, "Começar"));
  await bia.getByText("Você está de fora desta partida").waitFor();
  assert.equal(await bia.locator(".card").count(), 0);
  await bia.screenshot({ path: `${shots}/de-fora.png` });
  // Volta antes, se quiser, e sai de novo no meio.
  await press(button(bia, "Voltar a jogar"));
  await bia.locator(".card").waitFor();
  await press(button(host, "Sortear bola"));
  await bia.getByText("1 de 75 bolas").waitFor();
  await press(button(bia, "Ficar de fora desta partida"));
  await bia.locator(".card").waitFor({ state: "detached" });
  await press(button(host, "Encerrar partida"));
  await press(button(host, "Encerrar"));
  await press(button(host, "Começar"));
  await bia.locator(".card").waitFor();
  await press(button(host, "Sala"));
  await line.waitFor();
  assert.equal(await line.filter({ hasText: "de fora" }).count(), 0);
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await server.stop();
});

/** Um passe com o tamanho do verdadeiro. A assinatura quem confere é a entrada, aqui de mentira. */
const ticket = (seconds) => ["{\"alg\":\"ES256\"}", JSON.stringify({ aud: "bingo", exp: Math.floor(Date.now() / 1000) + seconds })].map((x) => Buffer.from(x).toString("base64url")).join(".") + "." + "s".repeat(86);

/** Imita a entrada do homelab: tudo pede passe, no cookie ou no cabeçalho, menos `/enter`, que troca um pelo outro. */
/** A entrada. `house` é a origem de quem está em casa e não precisa de passe. */
async function gate(port, house) {
  const known = (req) => {
    if (house && req.headers.origin === house) return true;
    const t = req.headers.authorization?.replace("Bearer ", "") ?? req.headers.cookie?.match(/bingo_guest=([^;]+)/)?.[1];
    return !!t?.endsWith("s".repeat(86)) && JSON.parse(Buffer.from(t.split(".")[1], "base64url")).exp * 1000 > Date.now();
  };
  const enter = `<script>document.cookie = "bingo_guest=" + location.hash.split("?t=")[1] + "; path=/"; location.replace("/" + location.hash);</script>`;
  const door = http.createServer((req, res) => {
    if (req.url === "/enter") return res.writeHead(200, { "content-type": "text/html" }).end(enter);
    if (!known(req)) return res.writeHead(401, { "content-type": "text/html" }).end("Barrado");
    req.pipe(http.request({ port, path: req.url, method: req.method, headers: req.headers }, (r) => r.pipe(res.writeHead(r.statusCode, r.headers))));
  });
  door.on("upgrade", (req, client, head) => {
    client.on("error", () => {});
    if (!known(req)) return client.end("HTTP/1.1 401 Unauthorized\r\n\r\n");
    const up = net.connect(port, "127.0.0.1", () => {
      up.write(`GET ${req.url} HTTP/1.1\r\n${Object.entries(req.headers).map(([k, v]) => `${k}: ${v}\r\n`).join("")}\r\n`);
      up.write(head);
      client.pipe(up).pipe(client);
    });
    up.on("error", () => {});
  });
  await new Promise((ok) => door.listen(0, "127.0.0.1", ok));
  return `http://127.0.0.1:${door.address().port}`;
}

/** O que o app do iPhone oferece à página, com o WebSocket nativo que manda o cabeçalho. */
async function app(p, server) {
  const open = new Map(), kept = {};
  await p.context().exposeFunction("device", ({ cmd, ...a }) => {
    if (cmd === "server") return server;
    if (cmd === "cast") p.askedTv = true;
    if (cmd === "casting") return p.tv ?? { state: "none", name: "" };
    if (cmd === "tv") (p.told ??= []).push(a);
    if (cmd === "scan") return p.qr ?? null;
    if (cmd === "load") return kept[a.key] ?? null;
    if (cmd === "save") kept[a.key] = a.value;
    if (cmd === "socket_send") open.get(a.id)?.send(a.d);
    if (cmd === "socket_close") open.get(a.id)?.close();
    if (cmd !== "socket") return null;
    const ws = new WebSocket(a.url, { headers: { Authorization: `Bearer ${a.token}` } });
    open.set(a.id, ws);
    const tell = (d) => p.evaluate((socket) => window.native({ socket }), { id: a.id, d }).catch(() => {});
    ws.onmessage = (e) => tell(e.data);
    ws.onclose = () => tell(null);
    ws.onerror = () => {};
    return null;
  });
  await p.context().addInitScript(() => (window.webkit = { messageHandlers: { bingo: { postMessage: (m) => window.device(m) } } }));
}

test("com o passe os convidados entram, e no fim do prazo caem", { timeout: 60_000 }, async () => {
  const server = await serve();
  const door = await gate(server.port, server.url);
  const host = await page("chromium", "about:blank", { rtc: false });
  await app(host, door);
  await host.goto(`${server.url}/host.html`);
  await press(button(host, "Mostrar na TV"));
  assert.equal(host.askedTv, true);
  await press(button(host, "Sala"));
  await host.getByText("Ligado", { exact: true }).waitFor();
  assert.equal(await host.locator(".number").count(), 1);

  // O anfitrião escaneia o passe na página inicial e os convites passam a levá-lo. De outro endereço ou vencido, não.
  await press(button(host, "Voltar ao início"));
  for (const [qr, text] of [["https://outro.exemplo/enter#?t=x", "Essa sala é de outro endereço"], [`${door}/enter#?t=${ticket(-1)}`, "O prazo desse QR Code acabou"]]) {
    host.qr = qr;
    await press(button(host, "Escanear o QR Code"));
    await host.getByText(text).waitFor();
  }
  const pass = ticket(16);
  host.qr = `${door}/enter#?t=${pass}`;
  await press(button(host, "Escanear o QR Code"));
  await press(button(host, "Sala"));
  await host.getByText("O convite vale até").waitFor();
  await host.getByText("Ligado", { exact: true }).waitFor();
  // De fora, o número sozinho não passa pela entrada: não aparece.
  assert.equal(await host.locator(".number").count(), 0);
  const link = `${door}/enter#${await host.evaluate(async () => (await import("./engine.js")).call("view").fragment)}?t=${pass}`;

  const stranger = await page("webkit", `${door}/${link.slice(link.indexOf("#")).split("?")[0]}`, { rtc: false });
  await stranger.getByText("Barrado").waitFor();
  const bia = await page("webkit", link, { rtc: false });
  await bia.getByLabel("Seu nome").fill("Bia");
  await press(button(bia, "Entrar na sala"));
  await bia.locator(".card").waitFor();
  // O convite que ela passa adiante é o mesmo link, inteiro.
  await press(button(bia, "Convidar"));
  const passed = decodeURIComponent(await bia.getByRole("link", { name: "Mandar no WhatsApp" }).getAttribute("href")).split(" ").pop();
  assert.equal(passed, link);

  // Fim do prazo: quem estava dentro cai, a página não abre mais, e o anfitrião volta ao endereço de casa.
  await bia.getByText("O prazo deste convite acabou").waitFor({ timeout: 20_000 });
  await bia.screenshot({ path: `${shots}/prazo.png` });
  await bia.reload();
  await bia.getByText("Barrado").waitFor();
  await host.locator(".number").waitFor();
  await host.getByText("Ligado", { exact: true }).waitFor();
  assert.deepEqual([...host.errors, ...bia.errors], []);
  await server.stop();
});

/** O lado do Google, de mentira: guarda quem escuta o canal do iPhone. */
const google = (context) => context.route("https://www.gstatic.com/**", (r) => r.fulfill({ contentType: "text/javascript", body: `
    window.cast = { framework: { CastReceiverContext: { getInstance: () => ({
      addCustomMessageListener: (ns, fn) => (window.phone = (data) => fn({ data }), window.channel = ns),
      start: (o) => (window.started = o) }) } } };` }));

test("o app que reabre com a TV já ligada volta a mandar o jogo para ela", { timeout: 60_000 }, async () => {
  const server = await serve();
  const host = await page("chromium", "about:blank", { rtc: false });
  await app(host, server.url);
  await host.goto(`${server.url}/host.html`);
  await press(button(host, "Começar"));
  await press(button(host, "Sortear bola"));
  await host.getByText("1 de 75 bolas").waitFor();
  assert.equal(host.told, undefined);

  // A TV ligou enquanto não havia página para ouvir o aviso.
  host.tv = { state: "on", name: "Sala de estar" };
  await host.reload();
  await host.getByText("TV: Sala de estar").waitFor();
  await host.waitForFunction(() => document.body.innerText.includes("1 de 75 bolas"));
  assert.equal(host.told.at(-1).view.game.drawn.length, 1);
  await press(button(host, "Sortear bola"));
  await host.getByText("2 de 75 bolas").waitFor();
  assert.equal(host.told.at(-1).view.game.drawn.length, 2);
  await host.evaluate(() => window.native({ cast: { state: "none", name: "TV" } }));
  await button(host, "Mostrar na TV").waitFor();

  // E o aviso que chega antes de a sala abrir não quebra a tela.
  await host.context().addInitScript(() => {
    let heard;
    Object.defineProperty(window, "native", { get: () => heard, set: (f) => { heard = f; if (String(f).includes("onTv")) f({ cast: { state: "busy", name: "TV" } }); } });
  });
  await host.reload();
  await host.getByText("TV: Sala de estar").waitFor();
  assert.deepEqual(host.errors, []);
  await server.stop();
});

test("o QR Code com passe aparece grande na TV", { timeout: 60_000 }, async () => {
  const server = await serve();
  const tv = await page("chromium", "about:blank", { size: { width: 1280, height: 720 } });
  await google(tv.context());
  await tv.goto(`${server.url}/tv`);
  await tv.waitForFunction(() => window.started);
  const invite = `https://bingo-guest.net.aac.gd/enter#1.${"a".repeat(22)}.${"b".repeat(43)}?t=${ticket(3600)}`;
  const people = [], prizes = [{ prize: "line", winners: [] }];
  for (const [name, game] of [["tv-passe-espera", null], ["tv-passe-jogo", { id: 1, mode: "75", drawn: [7, 22, 61], prizes, over: false, auto: false, paused: false, interval: 8 }]]) {
    await tv.evaluate((m) => window.phone(m), { view: { game, people, number: "12345678" }, invite });
    assert.equal(await tv.getByText("1234 5678").count(), 0);
    await tv.screenshot({ path: `${shots}/${name}.png`, type: "png" });
    // Grande na espera; no jogo não cabe grande, então não aparece.
    const dot = await tv.evaluate(() => { const s = document.querySelector(".qr svg"); return s && s.getBoundingClientRect().width / s.viewBox.baseVal.width; });
    game ? assert.equal(dot, null) : assert.ok(dot > 7, `${dot} px por quadradinho`);
  }
  assert.deepEqual(tv.errors, []);
  await server.stop();
});

test("a página da TV no Chromecast desenha o que o iPhone manda, sem entrar na sala", { timeout: 60_000 }, async () => {
  const server = await serve();
  const context = await browsers.chromium.newContext({ viewport: { width: 1280, height: 720 } });
  await google(context);
  const tv = await context.newPage(), errors = [], sockets = [];
  tv.on("pageerror", (e) => errors.push(String(e)));
  tv.on("websocket", (w) => sockets.push(w.url()));
  await tv.clock.install();
  await tv.goto(`${server.url}/tv`);
  await tv.waitForFunction(() => window.started);
  assert.deepEqual(await tv.evaluate(() => [window.channel, window.started.customNamespaces[window.channel], window.started.disableIdleTimeout]), ["urn:x-cast:app.bingo", "JSON", true]);
  const invite = `${server.url}/#1.${"a".repeat(22)}.${"b".repeat(43)}`, prizes = [{ prize: "line", winners: [] }];
  const game = { id: 1, mode: "75", drawn: [], prizes, over: false, auto: false, paused: false, interval: 8 };
  const tell = (g) => tv.evaluate((m) => window.phone(m), { view: { game: g, people: [], number: "12345678" }, invite });
  await tell(null);
  await tv.getByText("1234 5678").waitFor();
  await tell({ ...game, drawn: [7, 22] });
  await tv.locator(".spot").getByText("22").waitFor();
  await tell({ ...game, drawn: [7, 22, 61] });
  await tv.getByText("3 de 75 bolas").waitFor();
  await tv.screenshot({ path: `${shots}/tv-chromecast.png` });
  // O vídeo do fundo segura o protetor de tela e para quando o jogo fica sem novidade.
  assert.deepEqual(await tv.evaluate(() => { const v = document.querySelector("video"); return [v.muted, v.loop, v.paused]; }), [true, true, false]);
  await tv.clock.fastForward(21 * 60_000);
  assert.equal(await tv.evaluate(() => document.querySelector("video").paused), true);
  await tell({ ...game, drawn: [7, 22, 61, 3] });
  assert.equal(await tv.evaluate(() => document.querySelector("video").paused), false);
  assert.deepEqual([sockets, errors], [[], []]);
  await context.close();
  await server.stop();
});

test("o Bingo instalado abre pela página inicial e joga sem rede, e a versão nova não interrompe a partida", { timeout: 60_000 }, async () => {
  const web = mkdtempSync(`${tmpdir()}/bingo-web-`);
  cpSync(`${root}web`, web, { recursive: true });
  let server = await serve(0, web);
  const { port, url } = server;
  let host = await page("chromium", url, { rtc: false });
  const context = host.context();
  const sheet = await (await fetch(`${url}/app.webmanifest`)).json();
  assert.deepEqual([sheet.display, sheet.start_url, sheet.scope], ["standalone", "./", "./"]);
  for (const { src } of sheet.icons) assert.ok((await fetch(`${url}/${src}`)).ok, src);
  await host.evaluate(() => navigator.serviceWorker.ready.then(() => navigator.serviceWorker.controller || new Promise((ok) => (navigator.serviceWorker.oncontrollerchange = ok))));

  // Servidor desligado: reabre, sorteia e fala.
  await server.stop();
  await host.reload();
  await press(host.getByRole("link", { name: "Abrir minha sala" }));
  await press(button(host, "Começar"));
  await press(button(host, "Sortear bola"));
  await host.getByText("1 de 75 bolas").waitFor();
  await host.getByText("Sala", { exact: true }).click();
  await host.getByText("Desligado").waitFor();
  const [whole, part] = await host.evaluate(async () => {
    const all = new Uint8Array(await (await fetch("voice/75-1.mp3")).arrayBuffer());
    const some = await fetch("voice/75-1.mp3", { headers: { range: "bytes=10-19" } });
    return [[all.length > 1000, [...all.slice(10, 20)].join()], [some.status, [...new Uint8Array(await some.arrayBuffer())].join()]];
  });
  assert.deepEqual([whole[0], part[0], part[1]], [true, 206, whole[1]]);

  // Sai uma versão nova durante o jogo: a página aberta não muda, nem ao recarregar.
  writeFileSync(`${web}/index.html`, readFileSync(`${web}/index.html`, "utf8").replace("<title>Bingo", "<title>Bingo novo"));
  writeFileSync(`${web}/host.html`, readFileSync(`${web}/host.html`, "utf8").replace("Bingo: anfitrião", "Bingo: versão nova"));
  server = await serve(port, web);
  await host.evaluate(async () => {
    const r = await navigator.serviceWorker.getRegistration();
    await r.update();
    while (!r.waiting) await new Promise((ok) => setTimeout(ok, 50));
  });
  await host.reload();
  assert.equal(await host.title(), "Bingo: anfitrião");
  // A página inicial é onde ela assume, mesmo com a mesma aba aberta o tempo todo.
  await press(button(host, "Sala"));
  await press(button(host, "Voltar ao início"));
  await press(button(host, "Sair"));
  await host.waitForFunction(() => document.title === "Bingo novo");
  await press(host.getByRole("link", { name: "Abrir minha sala" }));
  await host.waitForFunction(() => document.title === "Bingo: versão nova");
  await host.getByText("1 de 75 bolas").waitFor();
  await host.evaluate(async () => { while ((await caches.keys()).length > 1) await new Promise((ok) => setTimeout(ok, 50)); });
  const fragment = await host.evaluate(async () => (await import("./engine.js")).call("view").fragment);
  // Volta à página inicial; quem só abre um convite não baixa nada disso.
  await press(button(host, "Sala"));
  await press(button(host, "Voltar ao início"));
  await press(button(host, "Sair"));
  await host.getByLabel("Número da sala").waitFor();
  const guest = await page("webkit", `${url}/#${fragment}`, { rtc: false });
  await guest.getByLabel("Seu nome").waitFor();
  assert.equal(await guest.getByLabel("Número da sala").count(), 0);
  assert.equal(await guest.evaluate(async () => (await navigator.serviceWorker?.getRegistrations())?.length ?? 0), 0);
  await server.stop();
  rmSync(web, { recursive: true });
});

test("no navegador, o anfitrião abre o passe e convida quem está fora de casa", { timeout: 60_000 }, async () => {
  const server = await serve(), door = await gate(server.port), pass = ticket(3600);
  const context = await browsers.webkit.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true });
  await context.addCookies([{ name: "bingo_guest", value: ticket(3000), url: door }]);
  const host = await context.newPage();
  host.touch = true;
  await host.goto(`${door}/enter#?t=${pass}`);
  await press(button(host, "Sala"));
  await host.getByText("O convite vale até").waitFor();
  await host.getByText("Ligado", { exact: true }).waitFor();
  assert.equal((await context.cookies()).find((c) => c.name === "bingo_guest").value, pass);
  const link = decodeURIComponent(await host.getByRole("link", { name: "Mandar no WhatsApp" }).getAttribute("href")).split(" ").pop();
  assert.ok(link.startsWith(`${door}/enter#1.`) && link.endsWith(`?t=${pass}`), link);
  const bia = await page("webkit", link, { rtc: false });
  await bia.getByLabel("Seu nome").fill("Bia");
  await press(button(bia, "Entrar na sala"));
  await bia.locator(".card").waitFor();
  await context.close();
  await server.stop();
});

test("o anfitrião joga com a própria cartela, e no sorteio do app ninguém escolhe a bola", { timeout: 60_000 }, async () => {
  const { server, host, bia, tv, all } = await party({ rtc: false });
  await press(button(host, "Jogo"));
  await host.screenshot({ path: `${shots}/sorteio.png` });
  await press(button(host, "Começar"));
  // Sorteio do app: a tabela só mostra, e não há como marcar nem desfazer.
  await button(host, "Sortear bola").waitFor();
  assert.equal(await host.locator(".board button").count(), 0);
  assert.equal(await button(host, "Desfazer bola").count(), 0);
  await press(button(host, "Encerrar partida"));
  await press(button(host, "Encerrar"));

  await press(button(host, "Minha cartela"));
  await host.getByLabel("Seu nome no jogo").fill("Antônio");
  await press(button(host, "Quero jogar"));
  await host.locator(".card").waitFor();
  await press(button(host, "Jogo"));
  await globe(host);
  await bia.getByText("0 de 75").waitFor({ state: "detached" });
  const nums = await (async () => {
    await press(button(host, "Minha cartela"));
    const found = await column(host, 0);
    await press(button(host, "Jogo"));
    return found;
  })();
  for (const n of nums) await mark(host, n);
  await bia.getByText("5 de 75 bolas · globo de verdade").waitFor();
  assert.equal(await button(host, "Sortear bola").count(), 0);
  await press(button(host, "Minha cartela"));
  await host.locator(".bean").nth(5).waitFor();
  await press(button(host, "Bingo!"));
  await Promise.all(all.map((p) => p.getByText("Linha: Antônio!").first().waitFor()));
  await press(button(host, "Continuar"));
  // Reabrir o app traz a mesma cartela, com as marcas.
  await host.reload();
  await press(button(host, "Minha cartela"));
  assert.deepEqual(await column(host, 0), nums);
  await press(button(host, "Ficar de fora desta partida"));
  await host.locator(".card").waitFor({ state: "detached" });
  // Não conta como convidado na lista da sala.
  await press(button(host, "Sala"));
  // Nas conexões o anfitrião aparece uma vez, com o nome com que joga.
  assert.deepEqual(await host.locator(".people li").filter({ hasText: "Antônio" }).allTextContents(), ["Antônio (anfitrião)Ligado"]);
  // A bola, o botão e a cartela cabem na tela de um iPhone de 6,1", descontados o relógio e a barra de baixo.
  await press(button(host, "Jogo"));
  await press(button(host, "Encerrar partida"));
  await press(button(host, "Encerrar"));
  await press(button(host, "O app sorteia"));
  await press(button(host, "Começar"));
  await press(button(host, "Sortear bola"));
  await press(button(host, "Minha cartela"));
  await host.getByText("1 de 75 bolas").waitFor();
  await host.locator(".card").waitFor();
  await host.screenshot({ path: `${shots}/minha-cartela.png` });
  const tall = await host.evaluate(() => document.querySelector("main").offsetHeight);
  assert.ok(tall <= 844 - 47 - 34, `${tall} px`);
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await server.stop();
});

test("no app, quem só quer jogar entra pelo número, sai e volta à mesma cartela", { timeout: 60_000 }, async () => {
  // As páginas moram no app; o orquestrador é outro endereço.
  const [inside, server] = [await serve(), await serve()];
  const host = await page("chromium", `${server.url}/host.html`, { rtc: false });
  await press(button(host, "Sala"));
  const number = (await host.locator(".number").textContent()).trim();
  const bia = await page("webkit", "about:blank", { rtc: false });
  await app(bia, server.url);
  await bia.goto(inside.url);
  assert.equal(await bia.locator(".install").count(), 0);
  // O leitor do iPhone devolve o texto; só vale o convite de uma sala deste endereço.
  await press(button(bia, "Escanear o QR Code"));
  bia.qr = "https://exemplo.com/";
  await press(button(bia, "Escanear o QR Code"));
  await bia.getByText("não é de uma sala do Bingo").waitFor();
  await bia.getByLabel("Seu nome").fill("Bia");
  await bia.getByLabel("Número da sala").fill(number);
  await press(button(bia, "Entrar na sala"));
  await bia.locator(".card").waitFor();
  const card = await column(bia, 0);
  await press(button(bia, "Voltar ao início"));
  await press(button(bia, "Sair"));
  await press(button(bia, "Voltar à última sala"));
  await bia.locator(".card").waitFor();
  assert.deepEqual(await column(bia, 0), card);
  // Comandar pelo app parte da mesma página, e sair no meio do jogo avisa.
  await press(button(bia, "Voltar ao início"));
  await press(button(bia, "Sair"));
  await press(bia.getByRole("link", { name: "Abrir minha sala" }));
  await press(button(bia, "Começar"));
  await press(button(bia, "Sala"));
  await bia.getByText("Ligado", { exact: true }).waitFor();
  await press(button(bia, "Voltar ao início"));
  await bia.getByText("O jogo fica parado até você voltar.").waitFor();
  await press(button(bia, "Sair"));
  await bia.getByLabel("Número da sala").waitFor();
  assert.deepEqual([...host.errors, ...bia.errors], []);
  await Promise.all([inside.stop(), server.stop()]);
});

test("o aviso para instalar aparece só no navegador e respeita o agora não", { timeout: 60_000 }, async () => {
  const server = await serve(), aviso = ".install";
  const open = async (kind, options, script) => {
    const context = await browsers[kind].newContext({ viewport: { width: 390, height: 844 }, ...options });
    if (script) await context.addInitScript(script);
    const p = await context.newPage();
    p.touch = kind === "webkit";
    p.errors = [];
    p.on("pageerror", (e) => p.errors.push(String(e)));
    await p.goto(server.url);
    await p.getByLabel("Número da sala").waitFor();
    return p;
  };
  // iPhone: mostra onde tocar; adiado, não volta tão cedo.
  const phone = { userAgent: devices["iPhone 15"].userAgent, hasTouch: true };
  const safari = await open("webkit", phone);
  await safari.locator(aviso).getByText("Adicionar à Tela de Início").waitFor();
  await safari.screenshot({ path: `${shots}/instalar-iphone.png` });
  await press(button(safari, "Agora não"));
  await safari.reload();
  await safari.getByLabel("Número da sala").waitFor();
  assert.equal(await safari.locator(aviso).count(), 0);
  // Na janela dentro de outro app não dá para instalar: manda abrir no navegador.
  const inside = await open("webkit", { ...phone, userAgent: phone.userAgent.replace(/Version.*/, "Mobile/15E148 Instagram 400.0") });
  await inside.locator(aviso).getByText("Abra esta página no navegador").waitFor();
  // Já instalado: nada.
  const installed = await open("webkit", phone, () => Object.defineProperty(navigator, "standalone", { value: true }));
  assert.equal(await installed.locator(aviso).count(), 0);
  // Android: um toque abre a instalação do próprio navegador.
  const android = await open("chromium", {});
  assert.equal(await android.locator(aviso).count(), 0);
  await android.evaluate(() => dispatchEvent(Object.assign(new Event("beforeinstallprompt", { cancelable: true }), { prompt: () => (window.asked = true), userChoice: Promise.resolve({ outcome: "accepted" }) })));
  await android.locator(aviso).waitFor();
  await android.screenshot({ path: `${shots}/instalar-android.png` });
  await press(button(android, "Instalar"));
  await android.locator(aviso).waitFor({ state: "detached" });
  assert.equal(await android.evaluate(() => window.asked), true);
  assert.deepEqual([safari, inside, installed, android].flatMap((p) => p.errors), []);
  await server.stop();
});

/** Um vídeo de câmera que mostra este QR Code, para o Chromium. */
async function filmed(p, text, file) {
  const [w, t] = [640, 480];
  const gray = await p.evaluate(async ([text, w, t]) => {
    const { call } = await import("./engine.js");
    const { size, path } = call("qr", { text }), pen = new OffscreenCanvas(w, t).getContext("2d");
    pen.fillStyle = "#445"; pen.fillRect(0, 0, w, t);
    // Torto e fora do centro, como na mão.
    pen.translate(w / 2 + 15, t / 2 - 10); pen.rotate(0.15); pen.scale(330 / size, 330 / size); pen.translate(-size / 2, -size / 2);
    pen.fillStyle = "#eee"; pen.fillRect(0, 0, size, size);
    pen.fillStyle = "#111"; pen.fill(new Path2D(path));
    return Array.from(pen.getImageData(0, 0, w, t).data.filter((_, i) => i % 4 === 0));
  }, [text, w, t]);
  const frame = Buffer.concat([Buffer.from("FRAME\n"), Buffer.from(gray), Buffer.alloc((w * t) / 2, 128)]);
  writeFileSync(file, Buffer.concat([Buffer.from(`YUV4MPEG2 W${w} H${t} F10:1 Ip A1:1 C420jpeg\n`), frame, frame]));
}

test("escanear o QR Code da TV entra na sala, também com passe", { timeout: 60_000 }, async () => {
  const server = await serve(), dir = mkdtempSync(`${tmpdir()}/bingo-`), door = await gate(server.port);
  const host = await page("chromium", `${server.url}/host.html`, { rtc: false });
  await press(button(host, "Sala"));
  await host.getByText("Ligado", { exact: true }).waitFor();
  const room = await host.evaluate(async () => (await import("./engine.js")).call("view").fragment);
  const film = async (name, text) => {
    await filmed(host, text, `${dir}/${name}.y4m`);
    const b = await chromium.launch({ args: ["--use-fake-ui-for-media-stream", "--use-fake-device-for-media-stream", `--use-file-for-fake-video-capture=${dir}/${name}.y4m`] });
    const p = await (await b.newContext({ viewport: { width: 390, height: 844 } })).newPage();
    p.setDefaultTimeout(15_000);
    p.errors = [];
    p.on("pageerror", (e) => p.errors.push(String(e)));
    return p;
  };
  const [bia, caio] = await Promise.all([film("casa", `${server.url}/#${room}`), film("outro", "https://exemplo.com/")]);
  await bia.goto(server.url);
  await press(button(bia, "Escanear o QR Code"));
  await bia.getByLabel("Seu nome").and(bia.locator(":focus")).fill("Bia");
  await press(button(bia, "Entrar na sala"));
  await bia.locator(".card").waitFor();
  // Um código qualquer não leva a lugar nenhum, e a câmera desliga.
  await caio.goto(server.url);
  await press(button(caio, "Escanear o QR Code"));
  await caio.getByText("não é de uma sala do Bingo").waitFor();
  assert.equal(await caio.locator("dialog").count(), 0);
  assert.equal(caio.url(), `${server.url}/`);
  // Sem licença para a câmera, resta o número.
  const davi = await page("chromium", server.url);
  await press(button(davi, "Escanear o QR Code"));
  await davi.getByText("Sem acesso à câmera").waitFor();
  // No app, o convite com passe entra pela conexão do próprio app.
  const eva = await page("webkit", "about:blank", { rtc: false });
  await app(eva, door);
  eva.qr = `${door}/enter#${room}?t=${ticket(40)}`;
  await eva.goto(server.url);
  await eva.getByLabel("Seu nome").fill("Eva");
  await press(button(eva, "Escanear o QR Code"));
  await eva.locator(".card").waitFor();
  assert.deepEqual([host, bia, caio, davi, eva].flatMap((p) => p.errors), []);
  await Promise.all([bia.context().browser().close(), caio.context().browser().close()]);
  rmSync(dir, { recursive: true });
  await server.stop();
});

test("as configurações mudam entre as partidas e até sair a primeira bola", { timeout: 60_000 }, async () => {
  const { server, host, bia, caio, tv, all } = await party({ rtc: false });
  await press(button(host, "Jogo"));
  await press(button(host, "Começar"));
  await Promise.all([bia, caio].map((p) => p.getByText("Valendo: Linha").waitFor()));
  const card = await column(bia, 0);
  // Com a cartela cheia vale tudo, e o resto fica marcado e travado.
  const boxes = ["Linha ou coluna", "Diagonal", "Cartela cheia"];
  const state = () => Promise.all(boxes.map(async (n) => [await host.getByLabel(n).isChecked(), await host.getByLabel(n).isDisabled()]));
  assert.deepEqual(await state(), [[true, true], [true, true], [true, false]]);
  // Já começou, mas sem bola: ainda muda, com as mesmas cartelas e sem novo anúncio. Todos veem, também na TV.
  await press(host.getByLabel("Cartela cheia"));
  assert.deepEqual(await state(), [[true, true], [true, false], [false, false]]);
  await press(host.getByLabel("Diagonal"));
  await Promise.all([bia, caio, tv].map((p) => p.getByText("Valendo: Linha ou coluna").waitFor()));
  await press(host.getByLabel("Cartela cheia"));
  await bia.getByText("Valendo: Linha, coluna ou diagonal").waitFor();
  assert.deepEqual(await state(), [[true, true], [true, true], [true, false]]);
  await host.screenshot({ path: `${shots}/premios.png` });
  // Sem a cartela cheia, volta o que o anfitrião tinha deixado.
  await press(host.getByLabel("Cartela cheia"));
  assert.deepEqual(await state(), [[true, true], [false, false], [false, false]]);
  await bia.getByText("Valendo: Linha ou coluna").waitFor();
  assert.deepEqual(await column(bia, 0), card);
  await press(button(host, "Globo de verdade"));
  assert.deepEqual((await host.evaluate(() => window.played)).filter((n) => n.startsWith("start")), ["start.mp3"]);
  // Saiu bola: as configurações somem.
  for (const n of card) await mark(host, n);
  await host.getByText("Prêmios", { exact: true }).waitFor({ state: "detached" });
  // Saiu o último prêmio: o botão principal leva à próxima, onde tudo pode mudar de novo.
  await press(button(bia, "Bingo!"));
  await host.getByText("Linha: Bia!").waitFor();
  await press(button(host, "Próxima partida"));
  await host.getByText("Fim da partida").waitFor();
  await press(button(host, "90 bolas"));
  await press(button(host, "Começar"));
  await bia.locator(".card.m90").waitFor();
  await press(button(host, "75 bolas"));
  await bia.locator(".card.m75").waitFor();
  // Ir e voltar, mudar no meio do jogo ou fechar a página: as últimas escolhas ficam.
  const kept = async () => (await host.getByLabel("Linha ou coluna").waitFor(), (await state()).map((x) => x[0]));
  assert.deepEqual(await kept(), [true, false, false]);
  await press(button(host, "O app sorteia"));
  await press(button(host, "Sortear bola"));
  await press(host.getByLabel("Sorteio automático"));
  await button(host, "Pausar").waitFor();
  await press(button(host, "Encerrar partida"));
  await press(button(host, "Encerrar"));
  await host.reload();
  assert.deepEqual(await kept(), [true, false, false]);
  assert.equal(await host.getByLabel("Automático", { exact: true }).isChecked(), true);
  assert.equal(await button(host, "O app sorteia").getAttribute("aria-pressed"), "true");
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await server.stop();
});

test("com o bingo automático o app acha quem ganhou e avisa uma vez", { timeout: 60_000 }, async () => {
  const { server, host, bia, all } = await party({ rtc: false });
  await press(button(host, "Jogo"));
  await press(host.getByLabel("Bingo automático"));
  await globe(host);
  await bia.getByText("0 de 75").waitFor({ state: "detached" });
  const nums = await column(bia, 0);
  for (const n of nums) await mark(host, n);
  await Promise.all(all.map((p) => p.getByText(/^Linha: .*Bia/).first().waitFor()));
  assert.equal(await button(bia, "Bingo!").count(), 0);
  await bia.locator(".bean").nth(5).waitFor();
  await bia.screenshot({ path: `${shots}/bingo-automatico.png` });
  await host.waitForFunction(() => window.played.includes("won-line.mp3"));
  const said = await host.evaluate(() => window.played);
  assert.deepEqual(said.slice(-2), [`75-${nums[4]}.mp3`, "won-line.mp3"]);
  assert.deepEqual(all.flatMap((p) => p.errors), []);
  await server.stop();
});

test("a cartela impressa é conferida pelo QR Code, e a de outro sistema é recusada", { timeout: 60_000 }, async () => {
  const server = await serve();
  const host = await page("chromium", "about:blank", { rtc: false });
  await app(host, server.url);
  await host.goto(`${server.url}/host.html`);
  await press(button(host, "Começar"));
  await press(button(host, "Cartelas"));
  /** Imprime e lê, com o leitor do app, o QR Code da primeira cartela da folha. */
  const sheet = async (name) => {
    await press(button(host, "Imprimir para 75 bolas"));
    await host.locator("#sheet .paper").nth(11).waitFor({ state: "attached" });
    await host.pdf({ path: `${shots}/${name}.pdf`, preferCSSPageSize: true });
    return host.evaluate(async () => {
      const { call } = await import("./engine.js"), svg = document.querySelector("#sheet .qr svg").cloneNode(true);
      const img = new Image(), pen = new OffscreenCanvas(480, 480).getContext("2d");
      svg.setAttribute("xmlns", "http://www.w3.org/2000/svg");
      svg.setAttribute("width", 300), svg.setAttribute("height", 300);
      img.src = `data:image/svg+xml,${encodeURIComponent(svg.outerHTML)}`;
      await img.decode();
      pen.fillStyle = "#fff", pen.fillRect(0, 0, 480, 480), pen.drawImage(img, 90, 90);
      const gray = Array.from(pen.getImageData(0, 0, 480, 480).data).filter((_, i) => i % 4 === 0).map((n) => String.fromCharCode(n)).join("");
      return { code: document.querySelector("#sheet .paper p").textContent, qr: call("scan", { size: 480, gray: btoa(gray).replace(/\+/g, "-").replace(/\//g, "_").replace(/=/g, "") }).text };
    });
  };
  const check = async (qr, text) => {
    host.qr = qr;
    await press(button(host, "Escanear o QR Code"));
    await host.getByText(text).waitFor();
  };
  const short = await sheet("folha-curto");
  assert.match(short.code, /^\d+-\d{3}$/);
  assert.ok(short.qr.startsWith(`BINGO:${short.code}-`), short.qr);
  await check(short.qr, "Ainda não fechou");
  await press(button(host, "Fechar"));
  // Digitado sem o traço, no teclado de números.
  await host.getByLabel("Código da cartela").fill(short.code.replace("-", ""));
  await press(button(host, "Conferir código"));
  await host.getByText("Ainda não fechou").waitFor();
  await press(button(host, "Fechar"));
  await check(`${server.url}/#1.a.b`, "não é um código de cartela");

  await press(button(host, "Código longo"));
  await host.getByText("0000E-9SX02").waitFor();
  await check(short.qr, "Esta cartela tem código curto");
  await host.screenshot({ path: `${shots}/cartelas.png`, fullPage: true });
  const long = await sheet("folha-longo");
  assert.match(long.code, /^\w{5}-\w{5}$/);
  await check(long.qr, "Ainda não fechou");
  await press(button(host, "Fechar"));
  // Com bola na mesa, não muda mais.
  await press(button(host, "Jogo"));
  await press(button(host, "Sortear bola"));
  await press(button(host, "Cartelas"));
  await host.getByText("Só muda entre as partidas.").waitFor();
  assert.equal(await button(host, "Código curto").isDisabled(), true);
  assert.deepEqual(host.errors, []);
  await server.stop();
});
