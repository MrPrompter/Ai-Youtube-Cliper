use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use serde_json::Value;

use crate::core::bin_manager::{apply_bin_env, ffmpeg_command};
use crate::core::whisper_worker::resolve_peak_analyzer_script;
use crate::logger::AppLogger;
use crate::models::{apply_low_priority_no_window, format_hms, AudioPeak, CancellationToken};

pub struct AudioDspAnalyzer;

impl AudioDspAnalyzer {
    pub fn new() -> Self {
        Self
    }

    /// Detects hype audio peaks on PyTorch CUDA via `workers/peak_analyzer.py` (with throttled FFmpeg -threads 2),
    /// falling back to throttled Rust FFmpeg PCM RMS analysis if needed.
    pub fn detect_excitement_peaks<F>(
        &self,
        audio_path: &Path,
        cancel_token: &Arc<CancellationToken>,
        progress_callback: F,
    ) -> Result<Vec<AudioPeak>, String>
    where
        F: Fn(f32, String) + Send + Sync + 'static,
    {
        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        let peak_script = resolve_peak_analyzer_script();
        if peak_script.exists() {
            match self.run_python_cuda_peaks(&peak_script, audio_path, cancel_token, &progress_callback) {
                Ok(peaks) => return Ok(peaks),
                Err(err) => {
                    if cancel_token.is_cancelled() {
                        return Err("Cancelled by user".to_string());
                    }
                    AppLogger::warn(format!(
                        "Python CUDA peak analyzer fell back to Rust PCM DSP: {}",
                        err
                    ));
                }
            }
        }

        self.run_rust_pcm_peaks(audio_path, cancel_token, &progress_callback)
    }

    fn run_python_cuda_peaks<F>(
        &self,
        script_path: &Path,
        audio_path: &Path,
        cancel_token: &Arc<CancellationToken>,
        progress_callback: &F,
    ) -> Result<Vec<AudioPeak>, String>
    where
        F: Fn(f32, String),
    {
        AppLogger::emit_cmd_line(
            "CMD",
            "info",
            format!("python -u \"{}\" --audio \"{}\"", script_path.display(), audio_path.display()),
        );
        let mut cmd = Command::new("python");
        cmd.arg("-u")
            .arg(script_path)
            .arg("--audio")
            .arg(audio_path)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        apply_bin_env(&mut cmd);
        apply_low_priority_no_window(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn peak analyzer: {}", e))?;
        cancel_token.set_child_pid(Some(child.id()));

        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Failed to capture peak analyzer stdout".to_string())?;
        let stderr_pipe = child.stderr.take();
        let stderr_handle = thread::spawn(move || {
            let mut buf = String::new();
            if let Some(s) = stderr_pipe {
                let err_reader = BufReader::new(s);
                for line in err_reader.lines().map_while(Result::ok) {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() {
                        AppLogger::emit_cmd_line("APP", "stderr", trimmed);
                        if !buf.is_empty() {
                            buf.push('\n');
                        }
                        buf.push_str(trimmed);
                    }
                }
            }
            buf
        });

        let reader = BufReader::new(stdout);
        let mut final_peaks: Option<Vec<AudioPeak>> = None;

        for line in reader.lines() {
            if cancel_token.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                cancel_token.set_child_pid(None);
                let _ = stderr_handle.join();
                return Err("Cancelled by user".to_string());
            }

            if let Ok(line_str) = line {
                let trimmed = line_str.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                    match val["type"].as_str().unwrap_or("") {
                        "status" => {
                            let pct = val["progress"].as_f64().unwrap_or(20.0) as f32;
                            let msg = val["message"].as_str().unwrap_or("Analyzing audio on GPU...");
                            AppLogger::emit_cmd_line("APP", "stdout", msg);
                            progress_callback(pct, msg.to_string());
                        }
                        "result" => {
                            if let Ok(peaks) = serde_json::from_value::<Vec<AudioPeak>>(val["peaks"].clone()) {
                                final_peaks = Some(peaks);
                            }
                        }
                        "error" => {
                            let msg = val["message"].as_str().unwrap_or("Peak analyzer error").to_string();
                            AppLogger::emit_cmd_line("APP", "error", &msg);
                            let _ = child.kill();
                            let _ = child.wait();
                            cancel_token.set_child_pid(None);
                            let _ = stderr_handle.join();
                            return Err(msg);
                        }
                        _ => {}
                    }
                } else {
                    AppLogger::emit_cmd_line("APP", "stdout", trimmed);
                }
            }
        }

        let status = child
            .wait()
            .map_err(|e| format!("Failed to wait for peak analyzer: {}", e))?;
        cancel_token.set_child_pid(None);
        let stderr_text = stderr_handle.join().unwrap_or_default();

        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        if status.success() {
            if let Some(peaks) = final_peaks {
                return Ok(peaks);
            }
        }
        let err_detail = stderr_text.trim();
        if err_detail.is_empty() {
            Err("Peak analyzer did not return results".to_string())
        } else {
            Err(format!("Peak analyzer failed: {}", err_detail))
        }
    }

    fn run_rust_pcm_peaks<F>(
        &self,
        audio_path: &Path,
        cancel_token: &Arc<CancellationToken>,
        progress_callback: &F,
    ) -> Result<Vec<AudioPeak>, String>
    where
        F: Fn(f32, String),
    {
        progress_callback(10.0, "Decoding 16 kHz PCM stream (-threads 2)...".to_string());
        AppLogger::emit_cmd_line(
            "CMD",
            "info",
            format!("ffmpeg -v quiet -threads 2 -i \"{}\" -vn -ac 1 -ar 16000 -f s16le pipe:1", audio_path.display()),
        );

        let mut cmd = ffmpeg_command();
        cmd.args(["-v", "quiet", "-threads", "2", "-i"])
            .arg(audio_path)
            .args([
                "-vn",
                "-ac", "1",
                "-ar", "16000",
                "-f", "s16le",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        apply_low_priority_no_window(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to spawn ffmpeg for audio DSP: {}", e))?;

        cancel_token.set_child_pid(Some(child.id()));
        let mut stdout = child.stdout.take().ok_or_else(|| "Failed to capture ffmpeg stdout".to_string())?;

        progress_callback(30.0, "Computing audio RMS loudness envelope...".to_string());

        const SAMPLES_PER_WINDOW: usize = 8000;
        const BYTES_PER_WINDOW: usize = SAMPLES_PER_WINDOW * 2;

        let mut buf = vec![0u8; BYTES_PER_WINDOW];
        let mut rms_timeline: Vec<(f64, f32)> = Vec::new();
        let mut total_samples_processed = 0u64;

        loop {
            if cancel_token.is_cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                cancel_token.set_child_pid(None);
                return Err("Cancelled by user".to_string());
            }

            let mut bytes_read = 0;
            while bytes_read < BYTES_PER_WINDOW {
                match stdout.read(&mut buf[bytes_read..]) {
                    Ok(0) => break,
                    Ok(n) => bytes_read += n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(_) => break,
                }
            }

            if bytes_read == 0 {
                break;
            }

            let samples_in_chunk = bytes_read / 2;
            let mut sum_sq = 0.0f64;

            for i in 0..samples_in_chunk {
                let sample_bytes = [buf[i * 2], buf[i * 2 + 1]];
                let sample = i16::from_le_bytes(sample_bytes) as f64 / 32768.0;
                sum_sq += sample * sample;
            }

            total_samples_processed += samples_in_chunk as u64;
            let rms = (sum_sq / samples_in_chunk.max(1) as f64).sqrt() as f32;
            let time_sec = total_samples_processed as f64 / 16000.0;
            rms_timeline.push((time_sec, rms));
        }

        let _ = child.wait();
        cancel_token.set_child_pid(None);

        if cancel_token.is_cancelled() {
            return Err("Cancelled by user".to_string());
        }

        progress_callback(80.0, "Detecting excitement peaks and laughter bursts...".to_string());

        if rms_timeline.is_empty() {
            return Ok(Vec::new());
        }

        let count = rms_timeline.len() as f32;
        let avg_rms: f32 = rms_timeline.iter().map(|(_, r)| *r).sum::<f32>() / count;
        let variance: f32 = rms_timeline.iter().map(|(_, r)| (r - avg_rms).powi(2)).sum::<f32>() / count;
        let std_dev = variance.sqrt().max(0.001);

        let threshold = avg_rms + (1.85 * std_dev);
        let mut raw_peaks: Vec<AudioPeak> = Vec::new();

        for &(time_sec, rms) in &rms_timeline {
            if rms > threshold {
                let intensity = ((rms - threshold) / (std_dev * 3.0)).clamp(0.1, 1.0);
                raw_peaks.push(AudioPeak {
                    timestamp_sec: time_sec,
                    timestamp_formatted: format_hms(time_sec),
                    intensity,
                    peak_type: if intensity > 0.72 {
                        "High Energy Outburst / Scream".to_string()
                    } else {
                        "Laughter / Volume Spike".to_string()
                    },
                    streamer_confidence: None,
                });
            }
        }

        let mut consolidated_peaks: Vec<AudioPeak> = Vec::new();
        for peak in raw_peaks {
            if let Some(last) = consolidated_peaks.last_mut() {
                if (peak.timestamp_sec - last.timestamp_sec).abs() < 8.0 {
                    if peak.intensity > last.intensity {
                        last.intensity = peak.intensity;
                        last.timestamp_sec = peak.timestamp_sec;
                        last.timestamp_formatted = peak.timestamp_formatted;
                        last.peak_type = peak.peak_type;
                    }
                    continue;
                }
            }
            consolidated_peaks.push(peak);
        }

        progress_callback(100.0, format!("Detected {} audio peaks.", consolidated_peaks.len()));

        Ok(consolidated_peaks)
    }
}
