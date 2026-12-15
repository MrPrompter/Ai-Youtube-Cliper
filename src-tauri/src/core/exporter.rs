use std::fs::File;
use std::io::Write;
use std::path::Path;

use crate::models::{AudioPeak, Segment};

#[derive(Debug, Clone)]
pub enum TranscriptLine {
    Segment {
        #[allow(dead_code)]
        start_sec: f64,
        start_formatted: String,
        text: String,
        inline_peaks: Vec<AudioPeak>,
    },
    StandalonePeak(AudioPeak),
}

impl TranscriptLine {
    /// Returns the plain-text representation of this line, with audio peaks rendered in brackets with timestamps.
    pub fn format_line(&self, include_segment_timestamps: bool, include_peaks: bool) -> Option<String> {
        match self {
            TranscriptLine::Segment {
                start_formatted,
                text,
                inline_peaks,
                ..
            } => {
                let mut line = String::new();
                if include_segment_timestamps {
                    line.push_str(&format!("[{}] ", start_formatted));
                }
                line.push_str(text.trim());
                if include_peaks && !inline_peaks.is_empty() {
                    for p in inline_peaks {
                        line.push(' ');
                        line.push_str(&p.to_bracket_text());
                    }
                }
                Some(line)
            }
            TranscriptLine::StandalonePeak(peak) => {
                if include_peaks {
                    Some(peak.to_bracket_text())
                } else {
                    None
                }
            }
        }
    }
}

pub struct Exporter;

impl Exporter {
    /// Chronologically merges transcript segments and audio peaks so peaks inside a segment
    /// appear inline in brackets `[Audio Peak @ HH:MM:SS - ...]` and peaks in gaps appear in order.
    pub fn build_merged_transcript(segments: &[Segment], peaks: &[AudioPeak]) -> Vec<TranscriptLine> {
        let mut sorted_peaks: Vec<AudioPeak> = peaks.to_vec();
        sorted_peaks.sort_by(|a, b| {
            a.timestamp_sec
                .partial_cmp(&b.timestamp_sec)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let mut lines: Vec<TranscriptLine> = Vec::with_capacity(segments.len() + sorted_peaks.len());
        let mut peak_idx = 0usize;

        for seg in segments {
            while peak_idx < sorted_peaks.len() && sorted_peaks[peak_idx].timestamp_sec < seg.start {
                lines.push(TranscriptLine::StandalonePeak(sorted_peaks[peak_idx].clone()));
                peak_idx += 1;
            }

            let mut inline_peaks = Vec::new();
            while peak_idx < sorted_peaks.len() && sorted_peaks[peak_idx].timestamp_sec <= seg.end {
                inline_peaks.push(sorted_peaks[peak_idx].clone());
                peak_idx += 1;
            }

            lines.push(TranscriptLine::Segment {
                start_sec: seg.start,
                start_formatted: seg.start_formatted.clone(),
                text: seg.text.clone(),
                inline_peaks,
            });
        }

        while peak_idx < sorted_peaks.len() {
            lines.push(TranscriptLine::StandalonePeak(sorted_peaks[peak_idx].clone()));
            peak_idx += 1;
        }

        lines
    }

    /// Formats the complete transcript (with bracketed audio peak timestamps inline) as clean `.txt`.
    pub fn transcript_to_txt(
        segments: &[Segment],
        peaks: &[AudioPeak],
        include_segment_timestamps: bool,
        include_peaks: bool,
    ) -> String {
        let lines = Self::build_merged_transcript(segments, peaks);
        let mut out = Vec::with_capacity(lines.len());
        for line in &lines {
            if let Some(formatted) = line.format_line(include_segment_timestamps, include_peaks) {
                if !formatted.trim().is_empty() {
                    out.push(formatted);
                }
            }
        }
        out.join("\n")
    }

    /// Exports full transcript segments into an SRT subtitle file.
    pub fn transcript_to_srt(segments: &[Segment]) -> String {
        let mut srt = String::new();
        for (i, s) in segments.iter().enumerate() {
            let start_srt = format_srt_timestamp(s.start);
            let end_srt = format_srt_timestamp(s.end);

            srt.push_str(&format!("{}\n", i + 1));
            srt.push_str(&format!("{} --> {}\n", start_srt, end_srt));
            srt.push_str(&format!("{}\n\n", s.text));
        }
        srt
    }

    /// Saves content to a file on disk.
    pub fn save_to_file(path: &Path, content: &str) -> std::io::Result<()> {
        let mut file = File::create(path)?;
        file.write_all(content.as_bytes())?;
        Ok(())
    }
}

fn format_srt_timestamp(seconds: f64) -> String {
    let safe = if seconds.is_finite() { seconds.max(0.0) } else { 0.0 };
    let total_millis = (safe * 1000.0).round() as u64;
    let hrs = total_millis / 3_600_000;
    let mins = (total_millis % 3_600_000) / 60_000;
    let secs = (total_millis % 60_000) / 1_000;
    let millis = total_millis % 1_000;
    format!("{:02}:{:02}:{:02},{:03}", hrs, mins, secs, millis)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(id: usize, start: f64, end: f64, fmt_start: &str, text: &str) -> Segment {
        Segment {
            id,
            start,
            end,
            start_formatted: fmt_start.to_string(),
            end_formatted: fmt_start.to_string(),
            text: text.to_string(),
            words: Vec::new(),
            is_streamer: None,
            streamer_score: None,
        }
    }

    fn peak(ts: f64, fmt: &str, intensity: f32, ptype: &str) -> AudioPeak {
        AudioPeak {
            timestamp_sec: ts,
            timestamp_formatted: fmt.to_string(),
            intensity,
            peak_type: ptype.to_string(),
            streamer_confidence: None,
        }
    }

    #[test]
    fn test_merged_transcript_embeds_peaks_chronologically() {
        let segments = vec![
            seg(1, 5.0, 12.0, "00:00:05", "Hello bhai kya haal hai"),
            seg(2, 20.0, 28.0, "00:00:20", "Let's go clutch ho gaya!"),
        ];
        let peaks = vec![
            peak(2.0, "00:00:02", 0.65, "Laughter / Volume Spike"),
            peak(9.0, "00:00:09", 0.90, "High Energy Outburst / Scream"),
            peak(15.0, "00:00:15", 0.70, "Laughter / Volume Spike"),
            peak(32.0, "00:00:32", 0.85, "High Energy Outburst / Scream"),
        ];

        let txt = Exporter::transcript_to_txt(&segments, &peaks, true, true);
        let expected = [
            "[Audio Peak @ 00:00:02 - Laughter / Volume Spike (65%)]",
            "[00:00:05] Hello bhai kya haal hai [Audio Peak @ 00:00:09 - High Energy Outburst / Scream (90%)]",
            "[Audio Peak @ 00:00:15 - Laughter / Volume Spike (70%)]",
            "[00:00:20] Let's go clutch ho gaya!",
            "[Audio Peak @ 00:00:32 - High Energy Outburst / Scream (85%)]",
        ]
        .join("\n");

        assert_eq!(txt, expected);
    }

    #[test]
    fn test_transcript_without_segment_timestamps_keeps_bracketed_peaks() {
        let segments = vec![seg(1, 0.0, 10.0, "00:00:00", "Mast scene hai")];
        let peaks = vec![peak(4.0, "00:00:04", 0.80, "High Energy Outburst / Scream")];

        let txt = Exporter::transcript_to_txt(&segments, &peaks, false, true);
        assert_eq!(
            txt,
            "Mast scene hai [Audio Peak @ 00:00:04 - High Energy Outburst / Scream (80%)]"
        );
    }
}
