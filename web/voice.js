// Anuncia as bolas com os áudios gravados em voice/, em fila.
// No app quem toca é o iPhone, para a voz sair mesmo com o aparelho no silencioso.
const app = window.webkit?.messageHandlers?.bingo;
const player = new Audio();
let queue = [];
player.onended = player.onerror = () => {
  const next = queue.shift();
  if (next) play(next);
};
let turn = 0;
function play(name) {
  const mine = ++turn;
  player.src = `voice/${name}.mp3`;
  // Sem licença para tocar, esquece a fila. Interrompido pelo áudio seguinte, a fila já é dele.
  player.play().catch(() => mine === turn && (queue = []));
}
export function say(name, now = false) {
  if (app) return void app.postMessage({ cmd: "say", name, now });
  if (now) queue = [];
  if (now || player.paused || player.ended) play(name);
  else queue.push(name);
}
/** Cala na hora. */
export function hush() {
  if (app) return void app.postMessage({ cmd: "hush" });
  queue = [];
  player.pause();
}
/** O navegador só libera o som depois de um toque. */
export function unlock() {
  player.src = "voice/silence.mp3";
  player.play().catch(() => {});
}
/** Os jeitos de dizer a letra, com o começo do nome dos áudios. Em `off` quem fala é o anfitrião. */
export const STYLES = { letter: "75", phonetic: "75f", brazilian: "75b" };
let told;
/** Com o bingo automático (`calls`) o aviso vem junto com a bola: espera o número acabar e sai uma vez por prêmio. */
export function announce(event, mode, style, calls) {
  const again = calls && event.k === "check" && told?.k === "check" && told.check.prize === event.check.prize;
  told = event;
  if (style === "off" || again) return;
  if (event.k === "ball") say(`${mode === "75" ? STYLES[style] : mode}-${event.n}`, true);
  else if (event.k === "new") say("start", true);
  else if (event.k === "end") say("end");
  else if (event.k === "check") say(event.check.ok ? `won-${event.check.prize}` : "not-yet", !calls);
}
