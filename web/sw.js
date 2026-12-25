// Guarda o Bingo instalado inteiro, para abrir sem rede. O servidor escreve antes daqui VERSION e FILES.
//
// Uma versão é guardada por completo antes de valer, e só vale quando a página inicial abre de novo:
// nunca se misturam arquivos de duas versões nem se troca no meio de uma partida.
const NAME = `bingo-${VERSION}`;

addEventListener("install", (e) => e.waitUntil(
  caches.open(NAME).then((c) => c.addAll(FILES.map((f) => new Request(f, { cache: "reload" }))))));

addEventListener("activate", (e) => e.waitUntil((async () => {
  for (const old of await caches.keys()) if (old.startsWith("bingo-") && old !== NAME) await caches.delete(old);
  await clients.claim();
})()));

addEventListener("message", (e) => e.data === "now" && skipWaiting());

addEventListener("fetch", (e) => {
  if (e.request.method === "GET" && new URL(e.request.url).origin === location.origin) e.respondWith(answer(e.request));
});

async function answer(request) {
  const kept = await (await caches.open(NAME)).match(request, { ignoreSearch: true, ignoreVary: true });
  if (!kept) return fetch(request);
  // O Safari pede os áudios em pedaços e recusa o arquivo inteiro como resposta.
  const range = /^bytes=(\d+)-(\d*)$/.exec(request.headers.get("range") ?? "");
  if (!range) return kept;
  const body = await kept.arrayBuffer();
  const from = +range[1], to = Math.min(range[2] ? +range[2] : Infinity, body.byteLength - 1);
  if (from > to) return new Response(null, { status: 416, headers: { "content-range": `bytes */${body.byteLength}` } });
  return new Response(body.slice(from, to + 1), {
    status: 206,
    headers: { "content-type": kept.headers.get("content-type"), "content-range": `bytes ${from}-${to}/${body.byteLength}`, "content-length": to - from + 1 },
  });
}
