import { formatSeconds, type ClipCandidate, type Segment } from "../types";

export interface ParsedCustomClipsResult {
  clips: ClipCandidate[];
  skippedLines: string[];
}

const DEFAULT_SINGLE_CLIP_DURATION = 35;

/** Parses `HH:MM:SS(.ms)`, `MM:SS(.ms)`, or `123s` into seconds. */
export function parseTimeTokenToSeconds(raw: string): number | null {
  const cleaned = raw.trim().replace(/^\[|\]$/g, "");
  if (!cleaned) return null;

  const secSuffixMatch = /^(\d+(?:\.\d+)?)s$/i.exec(cleaned);
  if (secSuffixMatch) {
    const val = parseFloat(secSuffixMatch[1]);
    return Number.isFinite(val) && val >= 0 ? val : null;
  }

  if (cleaned.includes(":")) {
    const parts = cleaned.split(":");
    if (parts.length === 2 || parts.length === 3) {
      const nums = parts.map((p) => Number(p));
      if (nums.some((n) => !Number.isFinite(n) || n < 0)) return null;
      if (parts.length === 2) {
        const [mins, secs] = nums;
        if (secs >= 60) return null;
        return mins * 60 + secs;
      }
      const [hrs, mins, secs] = nums;
      if (mins >= 60 || secs >= 60) return null;
      return hrs * 3600 + mins * 60 + secs;
    }
  }

  return null;
}

function buildSnippetFromSegments(
  segments: Segment[],
  startSec: number,
  endSec: number
): string {
  if (segments.length === 0) return "";
  const overlapping = segments.filter((s) => s.end > startSec && s.start < endSec);
  if (overlapping.length === 0) return "";
  const joined = overlapping
    .map((s) => s.text.trim())
    .filter(Boolean)
    .join(" ");
  if (joined.length <= 260) return joined;
  return `${joined.slice(0, 257).trimEnd()}...`;
}

function cleanLabelText(raw: string): string {
  return raw
    .replace(/^[\s\-–—|:;,.\[\]()]+/, "")
    .replace(/[\s\-–—|:;,.\[\]()]+$/, "")
    .replace(/\s+/g, " ")
    .trim();
}

function makeCustomClip(
  startSec: number,
  endSec: number,
  rawLabel: string,
  segments: Segment[],
  totalDuration: number,
  seqIndex: number
): ClipCandidate {
  const ceiling = totalDuration > 0 ? totalDuration : Number.MAX_SAFE_INTEGER;
  let s = Math.max(0, startSec);
  let e = Math.min(ceiling, Math.max(s + 5, endSec));
  if (totalDuration > 0 && s >= totalDuration) {
    s = Math.max(0, totalDuration - 10);
    e = totalDuration;
  }
  const roundedStart = Math.round(s * 10) / 10;
  const roundedEnd = Math.round(e * 10) / 10;
  const duration = Math.max(1, Math.round((roundedEnd - roundedStart) * 10) / 10);

  const transcriptSnippet = buildSnippetFromSegments(segments, roundedStart, roundedEnd);
  let title = cleanLabelText(rawLabel);
  if (!title) {
    if (transcriptSnippet) {
      const words = transcriptSnippet.split(/\s+/).slice(0, 8);
      title = words.join(" ") + (transcriptSnippet.split(/\s+/).length > 8 ? "..." : "");
    } else {
      title = `Custom Moment @ ${formatSeconds(roundedStart)}`;
    }
  }

  const nonce = `${Date.now().toString(36)}-${seqIndex}-${Math.round(roundedStart * 10)}`;
  return {
    id: `custom-${nonce}`,
    title,
    peak_energy: 0,
    words_per_sec: 0,
    start_sec: roundedStart,
    end_sec: roundedEnd,
    duration_sec: duration,
    preview_text:
      transcriptSnippet ||
      `Custom timestamp range ${formatSeconds(roundedStart)} → ${formatSeconds(roundedEnd)}`,
    hook_tags: ["Custom Timestamp"],
  };
}

/**
 * Parses pasted custom timestamps in single (`04:15`, `1:02:30 Intro`) or range
 * (`01:23 - 02:10`, `01:23 to 02:10 Clutch`, `45s - 90s`) formats across multiple lines.
 */
export function parseCustomTimestamps(
  rawInput: string,
  segments: Segment[],
  totalDuration: number,
  defaultDurationSecs = DEFAULT_SINGLE_CLIP_DURATION
): ParsedCustomClipsResult {
  const clips: ClipCandidate[] = [];
  const skippedLines: string[] = [];

  const lines = rawInput
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0);

  let seq = 0;

  // Regex for an explicit range: <timeA> <sep> <timeB>
  const rangeRegex =
    /(\[?\d{1,3}:\d{2}(?::\d{2})?(?:\.\d+)?\]?|\d+(?:\.\d+)?s?)\s*(?:-|–|—|->|→|~|\bto\b)\s*(\[?\d{1,3}:\d{2}(?::\d{2})?(?:\.\d+)?\]?|\d+(?:\.\d+)?s?)/i;

  // Regex for colon-formatted timestamps anywhere in a line
  const singleClockRegex = /\[?(\d{1,3}:\d{2}(?::\d{2})?(?:\.\d+)?)\]?/g;

  for (const line of lines) {
    const rangeMatch = rangeRegex.exec(line);
    if (rangeMatch) {
      const rawA = rangeMatch[1];
      const rawB = rangeMatch[2];
      // If neither has ':' or 's', be cautious that "10 - 20" only parses when both look numeric
      const hasExplicitUnit =
        rawA.includes(":") ||
        rawB.includes(":") ||
        /s$/i.test(rawA) ||
        /s$/i.test(rawB);
      const tA =
        parseTimeTokenToSeconds(rawA) ??
        (hasExplicitUnit || /^\d+(?:\.\d+)?$/.test(rawA) ? parseFloat(rawA) : null);
      const tB =
        parseTimeTokenToSeconds(rawB) ??
        (hasExplicitUnit || /^\d+(?:\.\d+)?$/.test(rawB) ? parseFloat(rawB) : null);

      if (tA !== null && tB !== null && Number.isFinite(tA) && Number.isFinite(tB)) {
        const startSec = Math.min(tA, tB);
        const endSec = Math.max(tA, tB);
        const label =
          line.slice(0, rangeMatch.index) +
          " " +
          line.slice(rangeMatch.index + rangeMatch[0].length);
        clips.push(makeCustomClip(startSec, endSec, label, segments, totalDuration, seq++));
        continue;
      }
    }

    // Check for one or more single clock timestamps on the line (e.g. `01:20, 05:40` or `04:15 Clutch`)
    const matches = Array.from(line.matchAll(singleClockRegex));
    const validTimes: { sec: number; index: number; len: number }[] = [];
    for (const m of matches) {
      const sec = parseTimeTokenToSeconds(m[1]);
      if (sec !== null) {
        validTimes.push({ sec, index: m.index ?? 0, len: m[0].length });
      }
    }

    if (validTimes.length === 1) {
      const t = validTimes[0];
      const label = line.slice(0, t.index) + " " + line.slice(t.index + t.len);
      clips.push(
        makeCustomClip(
          t.sec,
          t.sec + defaultDurationSecs,
          label,
          segments,
          totalDuration,
          seq++
        )
      );
      continue;
    }

    if (validTimes.length > 1) {
      for (const t of validTimes) {
        clips.push(
          makeCustomClip(
            t.sec,
            t.sec + defaultDurationSecs,
            "",
            segments,
            totalDuration,
            seq++
          )
        );
      }
      continue;
    }

    // Also allow a standalone seconds token like `125s` or `125s Intro`
    const secSingleMatch = /(?:^|\s)(\d+(?:\.\d+)?s)(?:\s|$)/i.exec(line);
    if (secSingleMatch) {
      const sec = parseTimeTokenToSeconds(secSingleMatch[1]);
      if (sec !== null) {
        const label = line.replace(secSingleMatch[1], " ");
        clips.push(
          makeCustomClip(
            sec,
            sec + defaultDurationSecs,
            label,
            segments,
            totalDuration,
            seq++
          )
        );
        continue;
      }
    }

    skippedLines.push(line);
  }

  return { clips, skippedLines };
}
