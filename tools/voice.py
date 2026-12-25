"""Gera web/voice/*.mp3 com a voz aberta pt_BR "cadu" do Piper (CC0).

uso: uv run --with piper-tts tools/voice.py PASTA_DO_MODELO [COMEÇO_DO_NOME]   (precisa de ffmpeg)
Com o começo do nome, como 75f-, grava só esses áudios.
O modelo está em huggingface.co/rhasspy/piper-voices, pt/pt_BR/cadu/medium.
"""
import os, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import numpy as np
from piper_tts import PiperVoice, SynthesisConfig

DIGITS = "zero um dois três quatro cinco seis sete oito nove".split()
LETTERS = ["Bê", "I", "Ene", "Gê", "Ó"]  # "Í" sairia "i agudo"
PHONETIC = ["Bravo", "Índia", "Novêmber", "Golfe", "Óscar"]
BRAZILIAN = ["bola", "igreja", "navio", "gato", "ovo"]
VOICE = os.environ.get("VOICE", "cadu")
out = Path(os.environ.get("OUT", Path(__file__).parent.parent / "web/voice"))


def digits(n):
    return "" if n < 10 else " " + ", ".join(DIGITS[int(d)] for d in str(n)).capitalize() + "."


texts = {f"75-{n}": f"Letra {LETTERS[(n - 1) // 15]}, número {n}.{digits(n)}" for n in range(1, 76)}
texts |= {f"75f-{n}": f"{PHONETIC[(n - 1) // 15]}, número {n}.{digits(n)}" for n in range(1, 76)}
texts |= {f"75b-{n}": f"{LETTERS[(n - 1) // 15]} de {BRAZILIAN[(n - 1) // 15]}, número {n}.{digits(n)}" for n in range(1, 76)}
texts |= {f"90-{n}": f"Número {n}.{digits(n)}" for n in range(1, 91)}
texts |= {
    "start": "Vai começar o bingo! Boa sorte!",
    "end": "Fim da partida. Obrigado por jogar!",
    "won-line": "Bingo! Linha conferida!",
    "won-two_lines": "Bingo! Duas linhas conferidas!",
    "won-full": "Bingo! Cartela cheia! Parabéns!",
    "not-yet": "Ainda não fechou. O jogo continua.",
}
texts = {k: v for k, v in texts.items() if k.startswith(tuple(sys.argv[2:]) or "")}
voice = PiperVoice.load(next(Path(sys.argv[1]).glob(f"pt_BR-{VOICE}-medium.onnx")))
rate = voice.config.sample_rate


def encode(name, pcm):
    # Sem o silêncio do começo (com folga, para não comer consoantes) e com o mesmo volume em todos.
    loud = np.flatnonzero(np.abs(pcm) > 0.02)
    pcm = pcm[max(loud[0] - rate // 12, 0) : loud[-1] + rate // 5]
    pcm = np.tanh(pcm * 0.16 / np.sqrt(np.mean(pcm**2)))
    cmd = ["ffmpeg", "-v", "error", "-y", "-f", "f32le", "-ar", str(rate), "-ac", "1", "-i", "-", "-b:a", "64k", out / f"{name}.mp3"]
    subprocess.run(cmd, input=pcm.astype(np.float32).tobytes(), check=True)


def speak(text):
    return np.concatenate([c.audio_float_array for c in voice.synthesize(text, SynthesisConfig(length_scale=1.15))])


with ThreadPoolExecutor(6) as pool:
    jobs = [pool.submit(encode, name, speak(text)) for name, text in texts.items()]
    jobs.append(pool.submit(encode, "silence", np.pad(np.full(9, 0.03), 2000)))
    [j.result() for j in jobs]
print(len(texts), "áudios")
