#!/usr/bin/env python3
"""
Lightweight Streamer vs. Game Voiceprint Brain (ONNX Runtime <= 0.4 GB VRAM, Low CPU).

Runs sequentially after Whisper unloads:
- Loads a lightweight ~25 MB WeSpeaker ResNet34 ONNX voiceprint model (no HF token, no Pyannote)
  via onnxruntime (CUDAExecutionProvider -> DmlExecutionProvider -> CPUExecutionProvider).
- Samples one clean 2.5-second voiced window per transcript segment directly via PyAV seek
  (never scans the full 10-hour waveform).
- Combines each segment's voice embedding with its Stereo Mono-Center Mic Score (L/R correlation).
- Auto-locks the dominant recurring voice cluster across start/middle/end of the VOD,
  persists per-channel voiceprints in library/voiceprints/<channel_id>.json, and supports
  1-click manual override (--lock_start / --lock_end) without re-transcribing.
"""

import os

os.environ["ORT_DISABLE_TELEMETRY"] = "1"
os.environ["OMP_NUM_THREADS"] = "4"

import argparse
from datetime import datetime, timezone
import gc
import json
import math
import subprocess
import sys
import urllib.request
from typing import Any

import numpy as np

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
if hasattr(sys.stderr, "reconfigure"):
    sys.stderr.reconfigure(encoding="utf-8", line_buffering=True)

SAMPLE_RATE = 16000
WINDOW_TARGET_SEC = 2.5
MIN_EMBED_SEC = 1.0
MAX_DECODE_SEC = 4.5
DEFAULT_MODEL_NAME = "wespeaker_en_voxceleb_resnet34_LM.onnx"
MODEL_URLS = [
    "https://github.com/k2-fsa/sherpa-onnx/releases/download/speaker-recongition-models/wespeaker_en_voxceleb_resnet34_LM.onnx",
    "https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM/resolve/main/voxceleb_resnet34_LM.onnx",
    "https://huggingface.co/onnx-community/wespeaker-voxceleb-resnet34-LM/resolve/main/onnx/model.onnx",
]


def emit(payload: dict[str, Any]) -> None:
    print(json.dumps(payload, ensure_ascii=False), flush=True)


def clamp(val: float, lo: float, hi: float) -> float:
    return max(lo, min(hi, val))


def sanitize_channel_id(raw: str | None) -> str:
    if not raw:
        return ""
    cleaned = "".join(c for c in raw.strip() if c.isalnum() or c in ("_", "-"))
    return cleaned[:96]


def ensure_speaker_model(custom_path: str | None = None) -> str | None:
    """Returns path to cached WeSpeaker ResNet34 ONNX (~25 MB), downloading once if online."""
    if custom_path and os.path.isfile(custom_path):
        return custom_path

    candidate_dirs = []
    env_models_dir = os.environ.get("YTTCLIPER_MODELS_DIR", "").strip()
    if env_models_dir:
        candidate_dirs.append(env_models_dir)
    candidate_dirs.append(os.path.join(os.path.dirname(os.path.abspath(__file__)), "models"))
    app_data_root = os.environ.get("APPDATA") or os.environ.get("LOCALAPPDATA") or os.path.expanduser("~")
    candidate_dirs.append(os.path.join(app_data_root, "com.aiyoutubecliper.app", "data", "models"))

    models_dir = None
    for d in candidate_dirs:
        if os.path.isfile(os.path.join(d, DEFAULT_MODEL_NAME)):
            models_dir = d
            break
    if models_dir is None:
        for d in candidate_dirs:
            try:
                os.makedirs(d, exist_ok=True)
                probe = os.path.join(d, f".write_probe_{os.getpid()}")
                with open(probe, "wb") as pf:
                    pf.write(b"ok")
                os.remove(probe)
                models_dir = d
                break
            except OSError:
                continue
    if models_dir is None:
        models_dir = candidate_dirs[-1]
        os.makedirs(models_dir, exist_ok=True)

    target = os.path.join(models_dir, DEFAULT_MODEL_NAME)
    if os.path.isfile(target) and os.path.getsize(target) > 1_000_000:
        return target

    tmp_target = target + ".part"
    for url in MODEL_URLS:
        try:
            emit({"type": "status", "message": "Downloading lightweight voiceprint model (~25 MB)..."})
            req = urllib.request.Request(url, headers={"User-Agent": "AIYouTubeCliper/1.0"})
            with urllib.request.urlopen(req, timeout=45) as resp, open(tmp_target, "wb") as out_f:
                while True:
                    chunk = resp.read(256 * 1024)
                    if not chunk:
                        break
                    out_f.write(chunk)
            if os.path.isfile(tmp_target) and os.path.getsize(tmp_target) > 1_000_000:
                os.replace(tmp_target, target)
                return target
        except Exception as exc:
            emit({"type": "warning", "message": f"Voiceprint model download attempt failed ({url}): {exc}"})
            if os.path.exists(tmp_target):
                try:
                    os.remove(tmp_target)
                except OSError:
                    pass

    return None


def create_ort_session(model_path: str):
    """Creates an ONNX Runtime InferenceSession with strict <=0.4 GB VRAM and CPU fallback."""
    import onnxruntime as ort

    available = ort.get_available_providers()
    candidates: list[list[Any]] = []
    if "CUDAExecutionProvider" in available:
        candidates.append([
            (
                "CUDAExecutionProvider",
                {
                    "gpu_mem_limit": str(400 * 1024 * 1024),
                    "arena_extend_strategy": "kSameAsRequested",
                },
            ),
            "CPUExecutionProvider",
        ])
    if "DmlExecutionProvider" in available:
        candidates.append(["DmlExecutionProvider", "CPUExecutionProvider"])
    candidates.append(["CPUExecutionProvider"])

    opts = ort.SessionOptions()
    opts.intra_op_num_threads = max(1, min(4, os.cpu_count() or 2))
    opts.inter_op_num_threads = 1
    opts.graph_optimization_level = ort.GraphOptimizationLevel.ORT_ENABLE_ALL

    for provs in candidates:
        try:
            sess = ort.InferenceSession(model_path, sess_options=opts, providers=provs)
            active = sess.get_providers()[0] if sess.get_providers() else "CPUExecutionProvider"
            return sess, active
        except Exception:
            continue
    raise RuntimeError("Failed to initialize ONNX Runtime session for speaker voiceprint model")


def _hz_to_mel(hz: np.ndarray | float) -> np.ndarray | float:
    return 1127.0 * np.log(1.0 + np.asarray(hz, dtype=np.float64) / 700.0)


def _mel_to_hz(mel: np.ndarray | float) -> np.ndarray | float:
    return 700.0 * (np.exp(np.asarray(mel, dtype=np.float64) / 1127.0) - 1.0)


_MEL_BANK_CACHE: np.ndarray | None = None


def _get_mel_filterbank(
    num_mel_bins: int = 80,
    n_fft: int = 512,
    sample_rate: int = SAMPLE_RATE,
    low_freq: float = 20.0,
    high_freq: float = 8000.0,
) -> np.ndarray:
    global _MEL_BANK_CACHE
    if _MEL_BANK_CACHE is not None:
        return _MEL_BANK_CACHE

    num_fft_bins = n_fft // 2 + 1
    fft_bin_width = sample_rate / float(n_fft)
    mel_low = float(_hz_to_mel(low_freq))
    mel_high = float(_hz_to_mel(high_freq))
    mel_points = np.linspace(mel_low, mel_high, num_mel_bins + 2)
    hz_points = _mel_to_hz(mel_points)
    bin_freqs = np.arange(num_fft_bins, dtype=np.float64) * fft_bin_width

    fbanks = np.zeros((num_fft_bins, num_mel_bins), dtype=np.float32)
    for m in range(num_mel_bins):
        left_hz = hz_points[m]
        center_hz = hz_points[m + 1]
        right_hz = hz_points[m + 2]
        up_slope = (bin_freqs - left_hz) / max(1e-9, center_hz - left_hz)
        down_slope = (right_hz - bin_freqs) / max(1e-9, right_hz - center_hz)
        fbanks[:, m] = np.maximum(0.0, np.minimum(up_slope, down_slope)).astype(np.float32)

    _MEL_BANK_CACHE = fbanks
    return fbanks


def compute_kaldi_fbank_np(mono_waveform_f32: np.ndarray, sample_rate: int = SAMPLE_RATE) -> np.ndarray:
    """
    Fast pure-NumPy Kaldi-compatible 80-bin log-Mel filterbank with per-utterance CMN.
    Zero torch import overhead (<1 ms per 2.5s window).
    Returns shape (1, frames, 80) float32.
    """
    wav = np.asarray(mono_waveform_f32, dtype=np.float32).reshape(-1)
    if wav.size < 400:
        wav = np.pad(wav, (0, 400 - wav.size), mode="edge")

    # Match Kaldi/torchaudio int16 scale convention
    scaled = wav * 32768.0
    frame_len = int(round(0.025 * sample_rate))  # 400
    frame_shift = int(round(0.010 * sample_rate))  # 160
    n_fft = 512

    num_frames = 1 + max(0, (scaled.size - frame_len) // frame_shift)
    idx = np.arange(frame_len)[None, :] + (np.arange(num_frames) * frame_shift)[:, None]
    frames = scaled[idx].astype(np.float32)

    # Remove DC offset per frame & apply pre-emphasis (0.97)
    frames = frames - frames.mean(axis=1, keepdims=True)
    pre = np.empty_like(frames)
    pre[:, 0] = frames[:, 0] * (1.0 - 0.97)
    pre[:, 1:] = frames[:, 1:] - 0.97 * frames[:, :-1]

    # Hamming window
    window = np.hamming(frame_len).astype(np.float32)[None, :]
    windowed = pre * window

    # Power spectrum
    spec = np.fft.rfft(windowed, n=n_fft, axis=1)
    power = (spec.real * spec.real + spec.imag * spec.imag).astype(np.float32)

    mel_bank = _get_mel_filterbank(num_mel_bins=80, n_fft=n_fft, sample_rate=sample_rate)
    mel_energy = np.matmul(power, mel_bank)
    log_fbank = np.log(np.maximum(mel_energy, np.float32(1.1920929e-07)))

    # Utterance-level Cepstral Mean Normalization (CMN)
    log_fbank = log_fbank - log_fbank.mean(axis=0, keepdims=True)
    return log_fbank[None, :, :].astype(np.float32)


def compute_mono_center_metrics(stereo_pcm: np.ndarray, is_stereo: bool) -> tuple[float, float, float]:
    """
    Computes (mono_center_score, voiced_rms, speech_band_ratio) on a stereo (2, N) array.
    Streamer mics are centered mono (~1.0 correlation); wide game SFX/NPCs have lower correlation.
    """
    if stereo_pcm.size == 0 or stereo_pcm.shape[1] < 160:
        return 0.5, 0.0, 0.0

    left = stereo_pcm[0]
    right = stereo_pcm[1] if stereo_pcm.shape[0] > 1 else stereo_pcm[0]
    mid = 0.5 * (left + right)
    side = 0.5 * (left - right)

    mid_rms = float(np.sqrt(np.mean(mid * mid)))
    side_rms = float(np.sqrt(np.mean(side * side)))

    # Speech band ratio (300 - 3400 Hz)
    n = mid.size
    win = np.hanning(n).astype(np.float32)
    spec = np.fft.rfft(mid * win)
    pwr = spec.real * spec.real + spec.imag * spec.imag
    freqs = np.fft.rfftfreq(n, d=1.0 / SAMPLE_RATE)
    speech_mask = (freqs >= 300.0) & (freqs <= 3400.0)
    total_pwr = float(np.sum(pwr[1:])) + 1e-8
    speech_ratio = float(np.sum(pwr[speech_mask]) / total_pwr)

    if not is_stereo:
        return 0.5, mid_rms, speech_ratio

    lc = left - np.mean(left)
    rc = right - np.mean(right)
    denom = float(np.linalg.norm(lc) * np.linalg.norm(rc))
    if denom < 1e-7:
        corr = 0.5
    else:
        corr = clamp(float(np.dot(lc, rc) / denom), 0.0, 1.0)

    center_iso = mid_rms / (mid_rms + side_rms + 1e-8)
    iso_norm = clamp((center_iso - 0.5) * 2.0, 0.0, 1.0)
    mono_center_score = clamp(0.65 * corr + 0.35 * iso_norm, 0.0, 1.0)
    return mono_center_score, mid_rms, speech_ratio


def select_best_voiced_subwindow(stereo_pcm: np.ndarray, target_samples: int) -> np.ndarray:
    """Picks the cleanest voiced 2.5s sub-window within a decoded segment slice."""
    n = stereo_pcm.shape[1]
    if n <= target_samples:
        return stereo_pcm

    mid = 0.5 * (stereo_pcm[0] + stereo_pcm[1])
    step = int(0.25 * SAMPLE_RATE)
    best_idx = max(0, (n - target_samples) // 2)
    best_energy = -1.0
    for s in range(0, n - target_samples + 1, step):
        sub = mid[s : s + target_samples]
        energy = float(np.mean(sub * sub))
        if energy > best_energy:
            best_energy = energy
            best_idx = s
    return stereo_pcm[:, best_idx : best_idx + target_samples]


class AudioWindowReader:
    """Random-access audio window decoder using PyAV seek (with FFmpeg CLI fallback)."""

    def __init__(self, audio_path: str):
        self.audio_path = audio_path
        self.container = None
        self.stream = None
        self.resampler = None
        self.is_stereo = True
        self._init_pyav()

    def _init_pyav(self) -> None:
        try:
            import av

            container = av.open(self.audio_path)
            audio_streams = [s for s in container.streams if s.type == "audio"]
            if not audio_streams:
                container.close()
                return
            stream = audio_streams[0]
            channels = getattr(stream.codec_context, "channels", 2) or 2
            self.is_stereo = channels >= 2
            self.container = container
            self.stream = stream
            self.resampler = av.audio.resampler.AudioResampler(
                format="fltp",
                layout="stereo",
                rate=SAMPLE_RATE,
            )
        except Exception:
            self.close()

    def close(self) -> None:
        if self.container is not None:
            try:
                self.container.close()
            except Exception:
                pass
            self.container = None
            self.stream = None
            self.resampler = None

    def read_window(self, start_sec: float, duration_sec: float) -> np.ndarray:
        """Returns float32 array of shape (2, N) at 16 kHz."""
        start_sec = max(0.0, start_sec)
        duration_sec = max(0.2, min(MAX_DECODE_SEC, duration_sec))
        target_samples = int(duration_sec * SAMPLE_RATE)

        if self.container is not None and self.stream is not None and self.resampler is not None:
            try:
                return self._read_pyav(start_sec, duration_sec, target_samples)
            except Exception:
                pass

        return self._read_ffmpeg(start_sec, duration_sec)

    def _read_pyav(self, start_sec: float, duration_sec: float, target_samples: int) -> np.ndarray:
        import av

        seek_pts = int(max(0.0, start_sec - 0.15) / float(self.stream.time_base))
        self.container.seek(seek_pts, stream=self.stream, backward=True, any_frame=False)
        self.resampler = av.audio.resampler.AudioResampler(
            format="fltp",
            layout="stereo",
            rate=SAMPLE_RATE,
        )

        chunks: list[np.ndarray] = []
        collected = 0
        end_sec = start_sec + duration_sec

        for frame in self.container.decode(self.stream):
            f_pts = float(frame.pts * self.stream.time_base) if frame.pts is not None else start_sec
            if f_pts + (frame.samples / float(frame.sample_rate or SAMPLE_RATE)) < start_sec:
                continue
            if f_pts > end_sec + 0.05 and collected >= target_samples:
                break

            resampled_frames = self.resampler.resample(frame)
            if not isinstance(resampled_frames, list):
                resampled_frames = [resampled_frames]

            for rf in resampled_frames:
                arr = rf.to_ndarray()  # shape: (2, samples) for fltp stereo
                if arr.ndim == 1:
                    arr = arr.reshape(-1, 2).T
                elif arr.shape[0] == 1:
                    if arr.shape[1] % 2 == 0:
                        packed = arr.reshape(-1)
                        arr = np.stack([packed[0::2], packed[1::2]], axis=0)
                    else:
                        arr = np.vstack([arr, arr])
                elif arr.shape[0] != 2 and arr.shape[1] == 2:
                    arr = arr.T
                arr = arr.astype(np.float32, copy=False)

                if f_pts < start_sec:
                    skip = int((start_sec - f_pts) * SAMPLE_RATE)
                    if skip >= arr.shape[1]:
                        f_pts += arr.shape[1] / float(SAMPLE_RATE)
                        continue
                    arr = arr[:, skip:]
                    f_pts = start_sec

                chunks.append(arr)
                collected += arr.shape[1]
                if collected >= target_samples:
                    break
            if collected >= target_samples:
                break

        if not chunks:
            return np.zeros((2, 0), dtype=np.float32)
        merged = np.concatenate(chunks, axis=1)
        return merged[:, :target_samples]

    def _read_ffmpeg(self, start_sec: float, duration_sec: float) -> np.ndarray:
        creation_flags = 0x08004000 if os.name == "nt" else 0
        cmd = [
            "ffmpeg",
            "-v",
            "error",
            "-ss",
            f"{start_sec:.3f}",
            "-t",
            f"{duration_sec:.3f}",
            "-threads",
            "2",
            "-i",
            self.audio_path,
            "-vn",
            "-ac",
            "2",
            "-ar",
            str(SAMPLE_RATE),
            "-f",
            "f32le",
            "pipe:1",
        ]
        proc = subprocess.run(
            cmd,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            creationflags=creation_flags,
            timeout=15,
        )
        if not proc.stdout:
            return np.zeros((2, 0), dtype=np.float32)
        arr = np.frombuffer(proc.stdout, dtype=np.float32).copy()
        n = (arr.size // 2) * 2
        if n == 0:
            return np.zeros((2, 0), dtype=np.float32)
        return arr[:n].reshape(-1, 2).T


def l2_normalize(vec: np.ndarray) -> np.ndarray:
    norm = float(np.linalg.norm(vec))
    if norm < 1e-8:
        return vec
    return (vec / norm).astype(np.float32)


def extract_embedding(session, input_name: str, mono_audio: np.ndarray) -> np.ndarray:
    """Runs WeSpeaker ONNX inference on one voiced window and returns an L2-normalized embedding."""
    min_samples = int(MIN_EMBED_SEC * SAMPLE_RATE)
    if mono_audio.size < min_samples:
        repeats = int(math.ceil(min_samples / max(1, mono_audio.size)))
        mono_audio = np.tile(mono_audio, repeats)[:min_samples]

    feats = compute_kaldi_fbank_np(mono_audio, SAMPLE_RATE)
    outputs = session.run(None, {input_name: feats})
    emb = np.asarray(outputs[0], dtype=np.float32).reshape(-1)
    return l2_normalize(emb)


def cluster_and_lock_streamer(
    embeddings: list[np.ndarray | None],
    times: list[float],
    mono_scores: list[float],
    voiced_flags: list[bool],
    total_duration: float,
    is_stereo_separated: bool,
    sim_threshold: float = 0.62,
) -> np.ndarray | None:
    """
    Clusters voiced segment embeddings via cosine similarity and locks the dominant
    cluster recurring across start, middle, and end of the VOD with high mono-center correlation.
    """
    valid_indices = [i for i, v in enumerate(voiced_flags) if v and embeddings[i] is not None]
    if not valid_indices:
        return None

    clusters: list[dict[str, Any]] = []
    for idx in valid_indices:
        emb = embeddings[idx]
        best_c = None
        best_sim = -1.0
        for c in clusters:
            sim = float(np.dot(emb, c["centroid"]))
            if sim > best_sim:
                best_sim = sim
                best_c = c
        if best_c is not None and best_sim >= sim_threshold:
            best_c["indices"].append(idx)
            # Incremental centroid update
            n_prev = len(best_c["indices"]) - 1
            mean_vec = (best_c["raw_sum"] + emb)
            best_c["raw_sum"] = mean_vec
            best_c["centroid"] = l2_normalize(mean_vec)
        else:
            clusters.append({
                "indices": [idx],
                "raw_sum": emb.copy(),
                "centroid": emb.copy(),
            })

    # One refinement pass: re-assign all voiced segments to nearest centroid
    if len(clusters) > 1:
        centroids = [c["centroid"] for c in clusters]
        reassigned: list[list[int]] = [[] for _ in clusters]
        for idx in valid_indices:
            emb = embeddings[idx]
            sims = [float(np.dot(emb, ctr)) for ctr in centroids]
            best_k = int(np.argmax(sims))
            reassigned[best_k].append(idx)
        refined = []
        for idxs in reassigned:
            if not idxs:
                continue
            mat = np.stack([embeddings[i] for i in idxs], axis=0)
            ctr = l2_normalize(np.mean(mat, axis=0))
            refined.append({"indices": idxs, "centroid": ctr})
        clusters = refined

    t_max = max(total_duration, max((times[i] for i in valid_indices), default=1.0), 1.0)
    t1 = t_max / 3.0
    t2 = (2.0 * t_max) / 3.0

    best_cluster = None
    best_rank = -1.0
    total_voiced = float(len(valid_indices))

    for c in clusters:
        idxs = c["indices"]
        thirds = set()
        for i in idxs:
            t = times[i]
            if t < t1:
                thirds.add(0)
            elif t < t2:
                thirds.add(1)
            else:
                thirds.add(2)
        coverage = len(thirds) / 3.0
        count_frac = len(idxs) / total_voiced
        mono_mean = float(np.mean([mono_scores[i] for i in idxs])) if is_stereo_separated else 0.5
        mono_bonus = 0.08 if (is_stereo_separated and mono_mean >= 0.85) else 0.0

        score = (0.45 * coverage) + (0.30 * count_frac) + (0.25 * mono_mean) + mono_bonus
        if score > best_rank:
            best_rank = score
            best_cluster = c

    return best_cluster["centroid"] if best_cluster is not None else None


def load_channel_voiceprint(voiceprints_dir: str, channel_id: str) -> np.ndarray | None:
    if not voiceprints_dir or not channel_id:
        return None
    path = os.path.join(voiceprints_dir, f"{channel_id}.json")
    if not os.path.isfile(path):
        return None
    try:
        with open(path, "r", encoding="utf-8") as f:
            data = json.load(f)
        vec = data.get("embedding")
        if isinstance(vec, list) and len(vec) >= 64:
            return l2_normalize(np.asarray(vec, dtype=np.float32))
    except Exception:
        pass
    return None


def save_channel_voiceprint(
    voiceprints_dir: str,
    channel_id: str,
    channel_name: str | None,
    centroid: np.ndarray,
    mono_center_mean: float,
    locked_manually: bool,
) -> str | None:
    if not voiceprints_dir or not channel_id:
        return None
    os.makedirs(voiceprints_dir, exist_ok=True)
    path = os.path.join(voiceprints_dir, f"{channel_id}.json")
    payload = {
        "channel_id": channel_id,
        "channel_name": channel_name or channel_id,
        "model": DEFAULT_MODEL_NAME,
        "embedding_dim": int(centroid.size),
        "embedding": [round(float(x), 6) for x in centroid.tolist()],
        "mono_center_mean": round(float(mono_center_mean), 4),
        "locked_manually": bool(locked_manually),
        "updated_at": datetime.now(timezone.utc).isoformat(),
    }
    with open(path, "w", encoding="utf-8") as f:
        json.dump(payload, f, ensure_ascii=False, indent=2)
    return path


def score_segments_with_voiceprint(
    segments: list[dict[str, Any]],
    embeddings: list[np.ndarray | None],
    mono_scores: list[float],
    speech_ratios: list[float],
    voiced_flags: list[bool],
    streamer_centroid: np.ndarray | None,
    is_stereo_separated: bool,
) -> int:
    """Tags every segment in-place with is_streamer (bool) and streamer_score (float)."""
    streamer_count = 0
    for i, seg in enumerate(segments):
        emb = embeddings[i]
        mono = mono_scores[i]
        speech_r = speech_ratios[i]
        is_voiced = voiced_flags[i]

        if streamer_centroid is not None and emb is not None and is_voiced:
            cos_sim = float(np.dot(emb, streamer_centroid))
            voice_norm = clamp((cos_sim - 0.15) / 0.65, 0.0, 1.0)
            if is_stereo_separated:
                score = clamp(0.72 * voice_norm + 0.28 * mono, 0.0, 1.0)
            else:
                score = voice_norm
            is_streamer = bool(score >= 0.46 and cos_sim >= 0.34)
        elif is_voiced:
            # Acoustic-only fallback when ONNX model isn't available offline
            speech_norm = clamp((speech_r - 0.12) / 0.55, 0.0, 1.0)
            if is_stereo_separated:
                score = clamp(0.65 * mono + 0.35 * speech_norm, 0.0, 1.0)
                is_streamer = bool(score >= 0.56 and mono >= 0.68)
            else:
                score = clamp(0.35 + 0.65 * speech_norm, 0.0, 1.0)
                is_streamer = bool(speech_r >= 0.18)
        else:
            score = 0.2
            is_streamer = False

        seg["is_streamer"] = is_streamer
        seg["streamer_score"] = round(float(score), 3)
        if is_streamer:
            streamer_count += 1
    return streamer_count


def analyze_speaker_voiceprints(
    audio_path: str,
    transcript_path: str,
    channel_id: str | None = None,
    channel_name: str | None = None,
    voiceprints_dir: str | None = None,
    lock_start: float | None = None,
    lock_end: float | None = None,
    model_path: str | None = None,
) -> dict[str, Any]:
    with open(transcript_path, "r", encoding="utf-8") as f:
        data = json.load(f)

    segments: list[dict[str, Any]] = data.get("segments") or []
    total_duration = float(data.get("total_duration") or 0.0)
    if not segments:
        return {"streamer_segments": 0, "total_segments": 0, "used_onnx": False}

    cid = sanitize_channel_id(channel_id)
    resolved_model = ensure_speaker_model(model_path)
    session = None
    input_name = ""
    active_provider = "none"

    if resolved_model is not None:
        try:
            session, active_provider = create_ort_session(resolved_model)
            input_name = session.get_inputs()[0].name
            emit({"type": "status", "message": f"Speaker Voiceprint Brain active ({active_provider})"})
        except Exception as exc:
            emit({"type": "warning", "message": f"ONNX voiceprint init failed, using acoustic fallback: {exc}"})
            session = None

    reader = AudioWindowReader(audio_path)
    embeddings: list[np.ndarray | None] = [None] * len(segments)
    mono_scores: list[float] = [0.5] * len(segments)
    speech_ratios: list[float] = [0.0] * len(segments)
    voiced_flags: list[bool] = [False] * len(segments)
    times: list[float] = [0.0] * len(segments)

    try:
        for i, seg in enumerate(segments):
            s_sec = float(seg.get("start") or 0.0)
            e_sec = float(seg.get("end") or s_sec)
            seg_dur = max(0.0, e_sec - s_sec)
            times[i] = 0.5 * (s_sec + e_sec)

            if seg_dur > WINDOW_TARGET_SEC:
                decode_dur = min(MAX_DECODE_SEC, seg_dur)
                decode_start = s_sec + max(0.0, (seg_dur - decode_dur) * 0.5)
                raw = reader.read_window(decode_start, decode_dur)
                win = select_best_voiced_subwindow(raw, int(WINDOW_TARGET_SEC * SAMPLE_RATE))
            else:
                decode_dur = max(0.35, min(WINDOW_TARGET_SEC, seg_dur if seg_dur >= 0.35 else 0.8))
                win = reader.read_window(s_sec, decode_dur)

            mono_score, mid_rms, speech_r = compute_mono_center_metrics(win, reader.is_stereo)
            mono_scores[i] = mono_score
            speech_ratios[i] = speech_r
            is_voiced = mid_rms >= 0.003 and win.shape[1] >= int(0.30 * SAMPLE_RATE)
            voiced_flags[i] = is_voiced

            if session is not None and is_voiced:
                mono_wav = 0.5 * (win[0] + win[1])
                try:
                    embeddings[i] = extract_embedding(session, input_name, mono_wav)
                except Exception:
                    embeddings[i] = None

        voiced_mono = [mono_scores[i] for i, v in enumerate(voiced_flags) if v]
        is_stereo_separated = (
            reader.is_stereo
            and len(voiced_mono) >= 4
            and float(np.percentile(voiced_mono, 25)) < 0.90
        )

        streamer_centroid: np.ndarray | None = None
        locked_manually = lock_start is not None and lock_end is not None

        if session is not None:
            if locked_manually:
                lo = float(lock_start) - 0.5
                hi = float(lock_end) + 0.5
                ref_embs = [
                    embeddings[i]
                    for i, seg in enumerate(segments)
                    if embeddings[i] is not None
                    and voiced_flags[i]
                    and float(seg.get("end") or 0.0) >= lo
                    and float(seg.get("start") or 0.0) <= hi
                ]
                if ref_embs:
                    streamer_centroid = l2_normalize(np.mean(np.stack(ref_embs, axis=0), axis=0))
                else:
                    span_dur = max(1.0, min(WINDOW_TARGET_SEC, float(lock_end) - float(lock_start)))
                    raw_ref = reader.read_window(float(lock_start), span_dur)
                    if raw_ref.shape[1] >= 160:
                        streamer_centroid = extract_embedding(
                            session, input_name, 0.5 * (raw_ref[0] + raw_ref[1])
                        )

                if streamer_centroid is not None and voiceprints_dir and cid:
                    mono_mean = float(np.mean(voiced_mono)) if voiced_mono else 0.9
                    save_channel_voiceprint(
                        voiceprints_dir, cid, channel_name, streamer_centroid, mono_mean, True
                    )
            else:
                saved = load_channel_voiceprint(voiceprints_dir or "", cid)
                if saved is not None:
                    # Verify saved voiceprint matches expected embedding dimension and appears in VOD
                    sample_emb = next((e for e in embeddings if e is not None), None)
                    if sample_emb is not None and sample_emb.size == saved.size:
                        matches = sum(
                            1 for e in embeddings if e is not None and float(np.dot(e, saved)) >= 0.48
                        )
                        if matches >= 2 or sum(1 for e in embeddings if e is not None) < 6:
                            streamer_centroid = saved
                            emit({"type": "status", "message": f"Loaded saved channel voiceprint ({cid})"})

                if streamer_centroid is None:
                    streamer_centroid = cluster_and_lock_streamer(
                        embeddings,
                        times,
                        mono_scores,
                        voiced_flags,
                        total_duration,
                        is_stereo_separated,
                    )
                    if streamer_centroid is not None and voiceprints_dir and cid:
                        matched_mono = [
                            mono_scores[i]
                            for i, e in enumerate(embeddings)
                            if e is not None and float(np.dot(e, streamer_centroid)) >= 0.50
                        ]
                        mono_mean = float(np.mean(matched_mono)) if matched_mono else 0.9
                        save_channel_voiceprint(
                            voiceprints_dir, cid, channel_name, streamer_centroid, mono_mean, False
                        )

        streamer_count = score_segments_with_voiceprint(
            segments,
            embeddings,
            mono_scores,
            speech_ratios,
            voiced_flags,
            streamer_centroid,
            is_stereo_separated,
        )

        # Safety guard: never allow 0 streamer segments if transcript has voiced speech and wasn't manually locked
        if streamer_count == 0 and any(voiced_flags) and not locked_manually:
            for seg in segments:
                seg["is_streamer"] = True
                seg["streamer_score"] = max(0.55, float(seg.get("streamer_score") or 0.55))
            streamer_count = len(segments)

        data["segments"] = segments
        with open(transcript_path, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=2)

        summary = {
            "type": "done",
            "streamer_segments": streamer_count,
            "total_segments": len(segments),
            "used_onnx": session is not None,
            "provider": active_provider,
            "channel_id": cid or None,
        }
        emit(summary)
        return summary
    finally:
        reader.close()
        if session is not None:
            del session
        gc.collect()


def main() -> None:
    parser = argparse.ArgumentParser(description="Lightweight Streamer vs. Game Voiceprint Brain")
    parser.add_argument("--audio", required=True, help="Path to local audio file")
    parser.add_argument("--transcript", required=True, help="Path to transcript JSON to tag in-place")
    parser.add_argument("--channel_id", default="", help="Normalized channel/source identifier")
    parser.add_argument("--channel_name", default="", help="Display channel name")
    parser.add_argument("--voiceprints_dir", default="", help="Directory for library/voiceprints/<channel_id>.json")
    parser.add_argument("--lock_start", type=float, default=None, help="Manual override window start (sec)")
    parser.add_argument("--lock_end", type=float, default=None, help="Manual override window end (sec)")
    parser.add_argument("--model_path", default="", help="Optional path to WeSpeaker ONNX model")
    args = parser.parse_args()

    audio_path = os.path.abspath(args.audio)
    transcript_path = os.path.abspath(args.transcript)
    if not os.path.exists(audio_path):
        emit({"type": "error", "message": f"Audio file not found: {audio_path}"})
        sys.exit(1)
    if not os.path.exists(transcript_path):
        emit({"type": "error", "message": f"Transcript file not found: {transcript_path}"})
        sys.exit(1)

    try:
        analyze_speaker_voiceprints(
            audio_path=audio_path,
            transcript_path=transcript_path,
            channel_id=args.channel_id or None,
            channel_name=args.channel_name or None,
            voiceprints_dir=args.voiceprints_dir or None,
            lock_start=args.lock_start,
            lock_end=args.lock_end,
            model_path=args.model_path or None,
        )
    except Exception as exc:
        emit({"type": "error", "message": f"Speaker brain error: {exc}"})
        sys.exit(1)


if __name__ == "__main__":
    main()
