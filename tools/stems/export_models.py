"""Exports the two Demucs v4 networks used by LIVEPLAYER's stem separator to
ONNX, with the STFT/iSTFT left outside the graph (crates/liveplayer-stems does
them in Rust, bit-compatible with PyTorch).

usage: python tools/stems/export_models.py <output folder>
       (pip install -r tools/stems/requirements.txt first)

Writes htdemucs_ft_drums.onnx (drum specialist of htdemucs_ft) and
htdemucs_6s.onnx (6 sources). Weights: Meta's pretrained Demucs (MIT licence),
downloaded by the demucs package the first time.

Graph inputs : mix  [1, 2, L]            normalised audio, L = 343980 (7.8 s)
               spec [1, 4, 2048, T]      complex-as-channels STFT of mix, T = 336
Graph outputs: zout [1, S, 4, 2048, T]   complex-as-channels spectrogram per source
               xt   [1, S, 2, L]         time-branch waveform per source
waveform = iSTFT(zout) + xt.
"""
import math, os, sys
import numpy as np
import torch
from demucs.pretrained import get_model
from demucs.htdemucs import HTDemucs
from einops import rearrange

torch.backends.mha.set_fastpath_enabled(False)  # the fused attention op has no ONNX export

def pick(name):
    if ":" in name:
        bag, src = name.split(":")
        b = get_model(bag)
        i = b.sources.index(src)
        return b.models[[k for k, w in enumerate(b.weights) if w[i] > 0][0]]
    m = get_model(name)
    return m.models[0] if hasattr(m, "models") else m


def core(self, mix, x):
    B, C, Fq, T = x.shape
    mean = x.mean(dim=(1, 2, 3), keepdim=True)
    std = x.std(dim=(1, 2, 3), keepdim=True)
    x = (x - mean) / (1e-5 + std)
    xt = mix
    meant = xt.mean(dim=(1, 2), keepdim=True)
    stdt = xt.std(dim=(1, 2), keepdim=True)
    xt = (xt - meant) / (1e-5 + stdt)
    saved, saved_t, lengths, lengths_t = [], [], [], []
    for idx, encode in enumerate(self.encoder):
        lengths.append(x.shape[-1])
        inject = None
        if idx < len(self.tencoder):
            lengths_t.append(xt.shape[-1])
            tenc = self.tencoder[idx]
            xt = tenc(xt)
            if not tenc.empty:
                saved_t.append(xt)
            else:
                inject = xt
        x = encode(x, inject)
        if idx == 0 and self.freq_emb is not None:
            frs = torch.arange(x.shape[-2], device=x.device)
            emb = self.freq_emb(frs).t()[None, :, :, None].expand_as(x)
            x = x + self.freq_emb_scale * emb
        saved.append(x)
    if self.crosstransformer:
        if self.bottom_channels:
            b, c, f, t = x.shape
            x = rearrange(x, "b c f t-> b c (f t)")
            x = self.channel_upsampler(x)
            x = rearrange(x, "b c (f t)-> b c f t", f=f)
            xt = self.channel_upsampler_t(xt)
        x, xt = self.crosstransformer(x, xt)
        if self.bottom_channels:
            x = rearrange(x, "b c f t-> b c (f t)")
            x = self.channel_downsampler(x)
            x = rearrange(x, "b c (f t)-> b c f t", f=f)
            xt = self.channel_downsampler_t(xt)
    for idx, decode in enumerate(self.decoder):
        skip = saved.pop(-1)
        x, pre = decode(x, skip, lengths.pop(-1))
        offset = self.depth - len(self.tdecoder)
        if idx >= offset:
            tdec = self.tdecoder[idx - offset]
            length_t = lengths_t.pop(-1)
            if tdec.empty:
                pre = pre[:, :, 0]
                xt, _ = tdec(pre, None, length_t)
            else:
                skip = saved_t.pop(-1)
                xt, _ = tdec(xt, skip, length_t)
    S = len(self.sources)
    L = mix.shape[-1]
    x = x.view(B, S, -1, Fq, T)
    x = x * std[:, None] + mean[:, None]
    xt = xt.view(B, S, -1, L)
    xt = xt * stdt[:, None] + meant[:, None]
    return x, xt

class Core(torch.nn.Module):
    def __init__(self, m):
        super().__init__(); self.m = m
    def forward(self, mix, spec):
        return core(self.m, mix, spec)


def export(name, outp):
    model = pick(name).eval()
    assert isinstance(model, HTDemucs)
    L = int(model.segment * model.samplerate)
    mix = torch.randn(1, 2, L) * 0.1
    z = model._spec(mix)
    spec = model._magnitude(z)
    with torch.no_grad():
        ref = model(mix)
        x, xt = Core(model)(mix, spec)
        y = model._ispec(model._mask(z, x), L) + xt
        diff = float((ref - y).abs().max())
        assert diff < 1e-4, f"split graph differs from the original: {diff}"
        torch.onnx.export(Core(model), (mix, spec), outp, input_names=["mix", "spec"],
                          output_names=["zout", "xt"], opset_version=17, do_constant_folding=True)
    try:
        import onnxruntime as ort
        sess = ort.InferenceSession(outp, providers=["CPUExecutionProvider"])
        zo, xto = sess.run(None, {"mix": mix.numpy(), "spec": spec.numpy()})
        y2 = (model._ispec(model._mask(z, torch.from_numpy(zo)), L) + torch.from_numpy(xto)).numpy()
        print(f"  ONNX Runtime vs PyTorch: max diff {np.abs(y2 - ref.numpy()).max():.2e}")
    except ImportError:
        pass
    print(f"  {outp} ({os.path.getsize(outp) / 1e6:.0f} MB), sources {model.sources}")


if __name__ == "__main__":
    out = sys.argv[1] if len(sys.argv) > 1 else "."
    os.makedirs(out, exist_ok=True)
    export("htdemucs_ft:drums", os.path.join(out, "htdemucs_ft_drums.onnx"))
    export("htdemucs_6s", os.path.join(out, "htdemucs_6s.onnx"))
