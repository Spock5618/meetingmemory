"""Speaker embeddings for the spike.

Replicates pyannote.audio's WeSpeaker front-end exactly:
  waveform * 2**15 -> torchaudio kaldi fbank (80 mel, 25/10 ms, hamming,
  dither=0, snip_edges=True, round_to_power_of_two=True) -> CMN over time.

This is what pyannote.audio does for `pyannote/wespeaker-voxceleb-resnet34-LM`
(see pyannote/audio/models/embedding/wespeaker/__init__.py), so the ONNX
models exported by sherpa-onnx can be compared on equal footing.
"""

from __future__ import annotations

import numpy as np
import onnxruntime as ort
import torch
from torchaudio.compliance import kaldi

SR = 16000


def fbank(wav: np.ndarray, sr: int = SR) -> np.ndarray:
    if sr != SR:
        raise ValueError("spike expects 16 kHz audio")
    w = torch.from_numpy(np.ascontiguousarray(wav, dtype=np.float32)) * (1 << 15)
    feats = kaldi.fbank(
        w[None, :],
        num_mel_bins=80,
        frame_length=25,
        frame_shift=10,
        sample_frequency=sr,
        dither=0.0,
        snip_edges=True,
        window_type="hamming",
        use_energy=False,
        round_to_power_of_two=True,
    )
    feats = feats - feats.mean(dim=0, keepdim=True)
    return feats.numpy()


class OnnxEmbedder:
    """sherpa-onnx / WeSpeaker / 3D-Speaker ONNX speaker embedder."""

    def __init__(self, path: str, threads: int = 4):
        so = ort.SessionOptions()
        so.intra_op_num_threads = threads
        so.inter_op_num_threads = 1
        so.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL
        self.sess = ort.InferenceSession(
            path, sess_options=so, providers=["CPUExecutionProvider"]
        )
        self.inp = self.sess.get_inputs()[0].name
        self.out_name = self.sess.get_outputs()[0].name
        shape = self.sess.get_outputs()[0].shape
        self.dim = int(shape[1])
        self.path = path

    def __call__(self, wav: np.ndarray) -> np.ndarray:
        feats = fbank(wav)[None, :, :]
        emb = self.sess.run([self.out_name], {self.inp: feats})[0][0]
        emb = np.asarray(emb, dtype=np.float32)
        n = float(np.linalg.norm(emb))
        return emb / (n + 1e-9)


def mean_embedding(embs: np.ndarray, weights: np.ndarray | None = None) -> np.ndarray:
    embs = np.asarray(embs, dtype=np.float32)
    if weights is None:
        m = embs.mean(axis=0)
    else:
        w = np.asarray(weights, dtype=np.float32)[:, None]
        m = (embs * w).sum(axis=0) / (w.sum() + 1e-9)
    return m / (np.linalg.norm(m) + 1e-9)
