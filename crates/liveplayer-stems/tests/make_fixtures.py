"""Regenerates tests/fixtures/*.bin from the PyTorch Demucs reference (dev only).
usage: python make_fixtures.py   (needs: torch, demucs==4.0.1)
Files are raw little-endian float32:
  stft_x.bin        input signal, N samples (1 channel)
  stft_re.bin/im    HTDemucs._spec(x): [BINS][T]
  stft_y.bin        HTDemucs._ispec(spec(x) with a known edit) : N samples
"""
import os
import numpy as np, torch
from demucs.htdemucs import HTDemucs

here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "fixtures")
os.makedirs(here, exist_ok=True)
m = HTDemucs(sources=["a"], audio_channels=1)
N = 20000
i = np.arange(N)
x = (np.sin(i * 0.013) * 0.5 + ((i * 7919 % 1000) / 1000.0 - 0.5) * 0.1).astype(np.float32)
xt = torch.from_numpy(x)[None, None]
z = m._spec(xt)[0, 0]  # [BINS, T] complex
# A deterministic edit so the inverse is tested on a spectrogram that is not
# exactly consistent: halve every odd bin.
z2 = z.clone(); z2[1::2] *= 0.5
y = m._ispec(z2[None, None], N)[0, 0]
x.tofile(os.path.join(here, "stft_x.bin"))
z.real.numpy().astype(np.float32).tofile(os.path.join(here, "stft_re.bin"))
z.imag.numpy().astype(np.float32).tofile(os.path.join(here, "stft_im.bin"))
y.numpy().astype(np.float32).tofile(os.path.join(here, "stft_y.bin"))
print("T =", z.shape[-1], "ok")
