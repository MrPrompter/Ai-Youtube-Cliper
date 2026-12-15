#!/usr/bin/env python3
"""
GPU-First Audio Peak & Hype Energy Analyzer (PyTorch CUDA, <= 7 GB VRAM, <= 512 MB RAM).

Extracts a lightweight 16 kHz mono 16-bit PCM stream via throttled FFmpeg (-threads 2,
BELOW_NORMAL_PRIORITY_CLASS) into a bounded <= 512 MB RAM buffer (streaming disk fallback
for multi-hour files), then computes RMS loudness & burst peaks on PyTorch CUDA.
"""

import argparse
import gc
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile

if hasattr(sys.stdout, "reconfigure"):
    sys.stdout.reconfigure(encoding="utf-8", line_buffering=True)
if hasattr(sys.stderr, "reconfigure"):
    sys.stderr.reconfigure(encoding="utf-8", line_buffering=True)

SAMPLE_RATE = 16000
CHANNELS = 2
BYTES_PER_SAMPLE = 2
WINDOW_SEC = 0.5
SAMPLES_PER_WINDOW = int(SAMPLE_RATE * WINDOW_SEC)  # 8000 samples per channel
BYTES_PER_WINDOW = SAMPLES_PER_WINDOW * CHANNELS * BYTES_PER_SAMPLE  # 32000 bytes (stereo)
MAX_RAM_BUFFER_BYTES = 512 * 1024 * 1024  # Strict 512 MB RAM ceiling


def format_hms(seconds: float) -> str:
    total = max(0, int(seconds))
    hrs = total // 3600
    mins = (total % 3600) // 60
    secs = total % 60
    return f"{hrs:02d}:{mins:02d}:{secs:02d}"


def emit(payload: dict) -> None:
    print(json.dumps(payload, ensure_ascii=False), flush=True)


def flush_gpu(torch_mod) -> None:
    gc.collect()
    if torch_mod is not None:
        try:
            if torch_mod.cuda.is_available():
                torch_mod.cuda.empty_cache()
                if hasattr(torch_mod.cuda, "ipc_collect"):
                    torch_mod.cuda.ipc_collect()
        except Exception:
            pass


def select_torch_device(torch_mod):
    """Selects CUDA/ROCm, DirectML (if available), or CPU cleanly without errors."""
    if torch_mod.cuda.is_available():
        try:
            torch_mod.cuda.set_per_process_memory_fraction(0.82)
        except Exception:
            pass
        is_rocm = getattr(torch_mod.version, "hip", None) is not None
        return torch_mod.device("cuda"), ("ROCm GPU" if is_rocm else "CUDA GPU"), True

    try:
        import torch_directml

        return torch_directml.device(), "DirectML GPU", True
    except Exception:
        return torch_mod.device("cpu"), "CPU", False


def _compute_window_features_gpu(torch_mod, stereo_samples, device):
    """Computes mid_rms, side_rms, and speech_band_ratio (300-3400 Hz) on GPU."""
    # stereo_samples shape: (N, SAMPLES_PER_WINDOW, 2)
    left = stereo_samples[:, :, 0]
    right = stereo_samples[:, :, 1]
    mid = 0.5 * (left + right)
    side = 0.5 * (left - right)

    mid_rms = torch_mod.sqrt(torch_mod.mean(mid * mid, dim=1))
    side_rms = torch_mod.sqrt(torch_mod.mean(side * side, dim=1))

    spec = torch_mod.fft.rfft(mid, dim=1)
    power = spec.real * spec.real + spec.imag * spec.imag
    # Frequency bin spacing = SAMPLE_RATE / SAMPLES_PER_WINDOW = 2.0 Hz/bin
    # 300..3400 Hz -> bins 150..1700; sub-bass < 140 Hz -> bins 1..70
    speech_power = torch_mod.sum(power[:, 150:1700], dim=1)
    total_power = torch_mod.sum(power[:, 1:], dim=1) + 1e-8
    speech_ratio = speech_power / total_power
    return mid_rms, side_rms, speech_ratio


def score_streamer_windows(
    mid_vals: list[float],
    side_vals: list[float],
    speech_vals: list[float],
    window_sec: float = WINDOW_SEC,
) -> tuple[list[dict], bool]:
    """
    Separates center-panned dry streamer mic peaks from wide-stereo game explosions/music/NPC dialogue.
    Returns (raw_peaks, is_stereo_separated).
    """
    if not mid_vals:
        return [], False

    n = len(mid_vals)
    avg_rms = sum(mid_vals) / n
    var = sum((r - avg_rms) ** 2 for r in mid_vals) / n
    std_dev = max(var ** 0.5, 0.001)

    active_side_ratios = [
        s / (m + 1e-6)
        for m, s in zip(mid_vals, side_vals)
        if m > max(0.005, avg_rms * 0.5)
    ]
    if active_side_ratios:
        sorted_sr = sorted(active_side_ratios)
        median_side_ratio = sorted_sr[len(sorted_sr) // 2]
    else:
        median_side_ratio = 0.0
    is_stereo_separated = median_side_ratio >= 0.06

    threshold = avg_rms + (1.85 * std_dev)
    raw_peaks = []
    for idx, mid_r in enumerate(mid_vals):
        if mid_r <= threshold:
            continue

        side_r = side_vals[idx]
        speech_r = speech_vals[idx]
        prev_r = mid_vals[idx - 1] if idx > 0 else mid_r
        delta = mid_r - prev_r

        # Center-mic isolation: 1.0 when L==R (pure center mic), ~0.5 when wide stereo
        center_iso = mid_r / (mid_r + side_r + 1e-6)
        speech_norm = min(1.0, max(0.0, (speech_r - 0.12) / 0.55))

        if is_stereo_separated:
            iso_norm = min(1.0, max(0.0, (center_iso - 0.52) / 0.38))
            streamer_conf = min(1.0, max(0.0, 0.62 * iso_norm + 0.38 * speech_norm))
            # Suppress wide-stereo game explosions, boss music, or reverberant NPC cutscenes
            if center_iso < 0.60 and speech_r < 0.38:
                continue
            if streamer_conf < 0.34:
                continue
        else:
            # Mono / dual-mono fallback: rely on vocal speech-band vs sub-bass/SFX rumble
            streamer_conf = min(1.0, max(0.0, 0.25 + 0.75 * speech_norm))
            if speech_r < 0.14:
                continue

        time_sec = (idx + 1) * window_sec
        burst_bonus = max(0.0, float(delta) / (std_dev * 2.5)) * 0.2
        intensity = min(1.0, max(0.1, ((mid_r - threshold) / (std_dev * 3.0)) + burst_bonus))
        if streamer_conf >= 0.62:
            peak_type = (
                "Streamer Outburst / Reaction"
                if intensity > 0.72
                else "Streamer Laughter / Hype"
            )
        else:
            peak_type = (
                "High Energy Outburst / Scream"
                if intensity > 0.72
                else "Laughter / Volume Spike"
            )

        raw_peaks.append(
            {
                "timestamp_sec": round(time_sec, 2),
                "timestamp_formatted": format_hms(time_sec),
                "intensity": round(intensity, 3),
                "peak_type": peak_type,
                "streamer_confidence": round(streamer_conf, 3),
            }
        )

    return raw_peaks, is_stereo_separated


def compute_rms_timeline_gpu(raw_source):
    """Compute (mid_rms, side_rms, speech_band_ratio) timeline on GPU in bounded RAM chunks."""
    import torch

    device, engine_label, _used_gpu = select_torch_device(torch)

    # 256 stereo windows = 128s per GPU chunk (~8 MB RAM)
    chunk_windows = 256
    chunk_bytes = chunk_windows * BYTES_PER_WINDOW
    mid_vals: list[float] = []
    side_vals: list[float] = []
    speech_vals: list[float] = []

    try:
        while True:
            chunk = raw_source.read(chunk_bytes)
            if not chunk:
                break
            usable_len = (len(chunk) // BYTES_PER_WINDOW) * BYTES_PER_WINDOW
            remainder = len(chunk) - usable_len

            if usable_len > 0:
                raw_t = torch.frombuffer(bytearray(chunk[:usable_len]), dtype=torch.int16)
                gpu_t = (raw_t.to(device=device, dtype=torch.float32) / 32768.0).view(
                    -1, SAMPLES_PER_WINDOW, CHANNELS
                )
                m_t, s_t, sp_t = _compute_window_features_gpu(torch, gpu_t, device)
                mid_vals.extend(m_t.detach().cpu().tolist())
                side_vals.extend(s_t.detach().cpu().tolist())
                speech_vals.extend(sp_t.detach().cpu().tolist())
                del raw_t, gpu_t, m_t, s_t, sp_t

            if remainder >= BYTES_PER_SAMPLE * CHANNELS * 160:
                frame_bytes = BYTES_PER_SAMPLE * CHANNELS
                tail_frames = remainder // frame_bytes
                tail_len = tail_frames * frame_bytes
                raw_tail = torch.frombuffer(
                    bytearray(chunk[usable_len : usable_len + tail_len]), dtype=torch.int16
                )
                gpu_tail = (raw_tail.to(device=device, dtype=torch.float32) / 32768.0).view(
                    tail_frames, CHANNELS
                )
                mid_tail = 0.5 * (gpu_tail[:, 0] + gpu_tail[:, 1])
                side_tail = 0.5 * (gpu_tail[:, 0] - gpu_tail[:, 1])
                mid_vals.append(float(torch.sqrt(torch.mean(mid_tail * mid_tail)).item()))
                side_vals.append(float(torch.sqrt(torch.mean(side_tail * side_tail)).item()))
                speech_vals.append(0.5)
                del raw_tail, gpu_tail, mid_tail, side_tail

        if not mid_vals:
            return [], engine_label

        raw_peaks, _ = score_streamer_windows(mid_vals, side_vals, speech_vals, WINDOW_SEC)
        return raw_peaks, engine_label
    finally:
        flush_gpu(torch)


def resolve_ffmpeg_bin() -> str:
    """Resolves ffmpeg from <bin_dir>/ffmpeg.exe (prepended to PATH) or portable fallback."""
    found = shutil.which("ffmpeg")
    if found:
        return found
    bin_name = "ffmpeg.exe" if os.name == "nt" else "ffmpeg"
    repo_bin = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "bin", bin_name)
    if os.path.isfile(repo_bin):
        return repo_bin
    exe_bin = os.path.join(os.path.dirname(os.path.abspath(sys.executable)), "bin", bin_name)
    if os.path.isfile(exe_bin):
        return exe_bin
    return "ffmpeg"


def extract_pcm_bounded(audio_path: str):
    """
    Streams 16 kHz mono s16le PCM from throttled FFmpeg (-threads 2, BELOW_NORMAL_PRIORITY_CLASS)
    into an io.BytesIO buffer up to 512 MB, spilling to temp disk for multi-hour files.
    """
    # CREATE_NO_WINDOW (0x08000000) | BELOW_NORMAL_PRIORITY_CLASS (0x00004000)
    creation_flags = 0x08004000 if os.name == "nt" else 0
    cmd = [
        resolve_ffmpeg_bin(),
        "-v",
        "quiet",
        "-threads",
        "2",
        "-i",
        audio_path,
        "-vn",
        "-ac",
        str(CHANNELS),
        "-ar",
        str(SAMPLE_RATE),
        "-f",
        "s16le",
        "pipe:1",
    ]
    proc = subprocess.Popen(
        cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        creationflags=creation_flags,
    )

    ram_buf = io.BytesIO()
    disk_file = None
    disk_path = None
    total_bytes = 0
    read_chunk_size = 1024 * 1024

    try:
        while True:
            data = proc.stdout.read(read_chunk_size) if proc.stdout else b""
            if not data:
                break
            if disk_file is None:
                if total_bytes + len(data) <= MAX_RAM_BUFFER_BYTES:
                    ram_buf.write(data)
                else:
                    fd, disk_path = tempfile.mkstemp(prefix="ytt_pcm_", suffix=".raw")
                    disk_file = os.fdopen(fd, "w+b")
                    disk_file.write(ram_buf.getvalue())
                    ram_buf.close()
                    ram_buf = None
                    disk_file.write(data)
            else:
                disk_file.write(data)
            total_bytes += len(data)

        proc.wait()
        if proc.stdout:
            proc.stdout.close()
        if proc.returncode != 0 and total_bytes == 0:
            raise RuntimeError("FFmpeg failed to decode 16 kHz PCM audio stream.")

        if disk_file is not None:
            disk_file.seek(0)
            return disk_file, disk_path, total_bytes, True
        else:
            ram_buf.seek(0)
            return ram_buf, None, total_bytes, False
    except Exception:
        try:
            proc.kill()
            proc.wait()
        except Exception:
            pass
        if ram_buf is not None:
            ram_buf.close()
        if disk_file is not None:
            disk_file.close()
        if disk_path and os.path.exists(disk_path):
            os.remove(disk_path)
        raise


def detect_peaks(audio_path: str):
    emit(
        {
            "type": "status",
            "progress": 12.0,
            "message": "Extracting 16 kHz PCM stream (FFmpeg -threads 2, <=512 MB RAM)...",
        }
    )
    stream_obj, disk_path, total_bytes, used_disk = extract_pcm_bounded(audio_path)

    try:
        mode_note = (
            "disk-chunk fallback"
            if used_disk
            else f"RAM buffer ({total_bytes / (1024 * 1024):.1f} MB)"
        )
        emit(
            {
                "type": "status",
                "progress": 55.0,
                "message": f"Scoring hype audio peaks ({mode_note})...",
            }
        )
        raw_peaks, engine = compute_rms_timeline_gpu(stream_obj)
    finally:
        stream_obj.close()
        if disk_path and os.path.exists(disk_path):
            os.remove(disk_path)

    consolidated = []
    for peak in raw_peaks:
        if consolidated and abs(peak["timestamp_sec"] - consolidated[-1]["timestamp_sec"]) < 8.0:
            if peak["intensity"] > consolidated[-1]["intensity"]:
                consolidated[-1] = peak
            continue
        consolidated.append(peak)

    emit(
        {
            "type": "status",
            "progress": 100.0,
            "message": f"Detected {len(consolidated)} hype audio peaks on {engine}.",
        }
    )
    return consolidated


def main():
    parser = argparse.ArgumentParser(description="CUDA-First Bounded-RAM Audio Peak Analyzer")
    parser.add_argument("--audio", required=True, help="Path to audio file")
    args = parser.parse_args()

    audio_path = os.path.abspath(args.audio)
    if not os.path.exists(audio_path):
        emit({"type": "error", "message": f"Audio file not found: {audio_path}"})
        sys.exit(1)

    try:
        peaks = detect_peaks(audio_path)
        emit({"type": "result", "peaks": peaks})
    except Exception as e:
        emit({"type": "error", "message": str(e)})
        sys.exit(1)


if __name__ == "__main__":
    main()
