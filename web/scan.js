// Lê um QR Code: no app, com o leitor do iPhone; no navegador, com a câmera e o motor.
import { call } from "./engine.js";
import { native } from "./native.js";
import { h } from "./ui.js";

/** Sem HTTPS o navegador não oferece a câmera. */
export const canScan = !!native || !!navigator.mediaDevices?.getUserMedia;
const SIZE = 480;

/** O texto do primeiro QR Code que aparecer, ou `null` se a pessoa fechar. Falha se não houver acesso à câmera. */
export async function scan() {
  if (native) return native("scan");
  const stream = await navigator.mediaDevices.getUserMedia({ video: { facingMode: "environment", width: { ideal: 1280 }, height: { ideal: 720 } } });
  const video = h("video.scan", { playsinline: true });
  video.muted = true;
  video.srcObject = stream;
  const box = h("dialog", {}, h("div.stack", {}, h("h2", {}, "Aponte para o QR Code"), video, h("button", { onclick: () => box.close() }, "Cancelar")));
  document.body.append(box);
  box.showModal();
  const pen = Object.assign(document.createElement("canvas"), { width: SIZE, height: SIZE }).getContext("2d", { willReadFrequently: true });
  try {
    await video.play();
    while (box.open) {
      const text = read(video, pen);
      if (text) return text;
      await new Promise((ok) => setTimeout(ok, 100));
    }
    return null;
  } finally {
    for (const track of stream.getTracks()) track.stop();
    box.remove();
  }
}

/** Procura no quadrado do meio, que é o que a pessoa vê. */
function read(video, pen) {
  const { videoWidth: w, videoHeight: t } = video, side = Math.min(w, t);
  if (!side) return null;
  pen.drawImage(video, (w - side) / 2, (t - side) / 2, side, side, 0, 0, SIZE, SIZE);
  const { data } = pen.getImageData(0, 0, SIZE, SIZE);
  let gray = "";
  for (let i = 0; i < data.length; i += 4) gray += String.fromCharCode((data[i] * 3 + data[i + 1] * 6 + data[i + 2]) / 10);
  return call("scan", { size: SIZE, gray: btoa(gray).replace(/\+/g, "-").replace(/\//g, "_").replace(/=/g, "") }).text;
}
