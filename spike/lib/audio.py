"""Minimal audio IO helpers for the spike (16 kHz mono WAV)."""

from __future__ import annotations

import numpy as np
from scipy.io import wavfile


def read_wav(path: str) -> tuple[np.ndarray, int]:
    sr, x = wavfile.read(path)
    if x.dtype == np.int16:
        x = x.astype(np.float32) / 32768.0
    elif x.dtype == np.int32:
        x = x.astype(np.float32) / 2147483648.0
    elif x.dtype == np.uint8:
        x = (x.astype(np.float32) - 128.0) / 128.0
    else:
        x = x.astype(np.float32)
    if x.ndim > 1:
        x = x.mean(axis=1)
    return x, sr


def crop(x: np.ndarray, sr: int, start: float, end: float) -> np.ndarray:
    a = max(0, int(round(start * sr)))
    b = min(len(x), int(round(end * sr)))
    return x[a:b]


def center_crop(x: np.ndarray, sr: int, max_seconds: float) -> np.ndarray:
    n = int(max_seconds * sr)
    if len(x) <= n:
        return x
    a = (len(x) - n) // 2
    return x[a : a + n]
