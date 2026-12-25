// O jogo de verdade: orquestrador, motor em WebAssembly e navegadores (Chromium e WebKit, o do iPhone).
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { mkdirSync } from "node:fs";
import { after, before, test } from "node:test";
import { chromium, webkit } from "playwright";

const root = new URL("..", import.meta.url).pathname;
const shots = `${root}build/shots`;
let browsers;
before(async () => {
  mkdirSync(shots, { recursive: true });
  browsers = { chromium: await chromium.launch(), webkit: await webkit.launch() };
});
const servers = new Set();
after(() => {
  for (const p of servers) p.kill("SIGKILL");
  return Promise.all(Object.values(browsers).map((b) => b.close()));
});

function serve(port = 0) {
  const p = spawn(`${root}server/target/release/bingo-server`, [`127.0.0.1:${port}`, `${root}web`]);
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
const winner = "Linha: Bia!";

test("partida completa só pelo relay, com impressão e conferência", { timeout: 60_000 }, async () => {
  const { server, host, bia, caio, tv, all } = await party({ rtc: false });
  await host.screenshot({ path: `${shots}/sala.png` });
  await tv.screenshot({ path: `${shots}/tv-convite.png` });
  await press(button(host, "Jogo"));
  await host.screenshot({ path: `${shots}/nova.png` });
  await press(button(host, "Começar"));

  const nums = await column(bia, 0);
  for (const n of nums.slice(0, 4)) await mark(host, n);
  await bia.getByText("4 de 75 bolas").waitFor();
  await press(bia.locator(".card").getByRole("button", { name: `B ${nums[0]}`, exact: true }));
  await bia.locator(".bean").nth(1).waitFor();
  await press(button(bia, "Bingo!"));
  await bia.getByText(`Ainda falta o ${nums[4]}`).waitFor();
  await mark(host, nums[4]);
  await bia.getByText("5 de 75 bolas").waitFor();
  await press(bia.getByLabel("Marcar sozinho"));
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

test("migra para a direta, segue sem orquestrador e volta ao relay", { timeout: 90_000 }, async () => {
  const { server, host, bia, tv, all } = await party({ rtc: true });
  const line = (name) => host.locator(".people li").filter({ hasText: name }).locator(".link");
  await Promise.all(["Bia", "Caio", "TV"].map((n) => line(n).filter({ hasText: /^Direta/ }).waitFor({ timeout: 25_000 })));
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
  await press(button(host, "Começar"));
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
  await press(button(host, "Sortear bola"));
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
  await press(button(host, "Começar"));
  await mark(host, 12);
  await host.getByText("Nenhuma bola ainda.").waitFor({ state: "detached" });
  assert.deepEqual(await heard(), ["start.mp3", "75-12.mp3"]);
  await pick("Fonético");
  await mark(host, 20);
  await host.getByText("2 de 75 bolas").waitFor();
  assert.deepEqual(await heard(), ["75f-20.mp3"]);
  await pick("Sem voz");
  await mark(host, 31);
  await host.getByText("3 de 75 bolas").waitFor();
  assert.deepEqual(await heard(), []);
  // A escolha fica guardada.
  await host.reload();
  await press(button(host, "Sala"));
  await host.getByText("quem canta as bolas é você").waitFor();
  await host.screenshot({ path: `${shots}/voz.png`, fullPage: true });
  assert.deepEqual(host.errors, []);
  // Todo áudio que a tela pode pedir existe.
  const files = [...Array(75)].flatMap((_, i) => [`75-${i + 1}`, `75f-${i + 1}`]).concat([...Array(90)].map((_, i) => `90-${i + 1}`), "start", "end", "won-line", "won-two_lines", "won-full", "not-yet");
  const missing = await Promise.all(files.map(async (f) => (await fetch(`${server.url}/voice/${f}.mp3`)).ok || f));
  assert.deepEqual(missing.filter((m) => m !== true), []);
  await server.stop();
});

test("um toque não se perde quando a tela muda debaixo do dedo", { timeout: 60_000 }, async () => {
  const { server, host, caio } = await party({ rtc: false });
  await press(button(host, "Jogo"));
  await press(button(host, "Começar"));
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
  await press(button(host, "Começar"));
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
