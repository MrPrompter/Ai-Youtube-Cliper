import { formatSeconds, type Segment } from "../types";

export interface ParsedTimestampSearch {
  isTimestampQuery: boolean;
  /** Exact parsed timestamp in seconds when query represents a full time or plain seconds. */
  targetSeconds: number | null;
  /** Normalized prefix/substring to check against formatted segment timestamps. */
  prefixQuery: string | null;
}

export interface SegmentSearchMatch {
  segment: Segment;
  key: string;
  textMatch: boolean;
  formattedTimeMatch: boolean;
  spanTimeMatch: boolean;
  isTimestampMatch: boolean;
  isBestMatch: boolean;
}

/**
 * Parses a transcript search bar input to detect timestamp search intent:
 * - `H:MM:SS` / `HH:MM:SS`
 * - `M:SS` / `MM:SS`
 * - Partial prefixes (`40:`, `00:04`, `1:02:`, `40:5`)
 * - Plain seconds (`90`, `90s`)
 */
export function parseTimestampSearchQuery(raw: string): ParsedTimestampSearch {
  const cleaned = raw.trim().replace(/^\[|\]$/g, "").trim();
  if (!cleaned) {
    return { isTimestampQuery: false, targetSeconds: null, prefixQuery: null };
  }

  // H:MM:SS or HH:MM:SS (with optional fractional seconds)
  const hmsMatch = /^(\d{1,2}):([0-5]\d):([0-5]\d)(?:\.\d+)?$/.exec(cleaned);
  if (hmsMatch) {
    const hrs = parseInt(hmsMatch[1], 10);
    const mins = parseInt(hmsMatch[2], 10);
    const secs = parseFloat(cleaned.split(":")[2]);
    const total = hrs * 3600 + mins * 60 + secs;
    return {
      isTimestampQuery: true,
      targetSeconds: Number.isFinite(total) ? total : null,
      prefixQuery: cleaned,
    };
  }

  // M:SS or MM:SS (with optional fractional seconds)
  const msMatch = /^(\d{1,3}):([0-5]\d)(?:\.\d+)?$/.exec(cleaned);
  if (msMatch) {
    const mins = parseInt(msMatch[1], 10);
    const secs = parseFloat(cleaned.split(":")[1]);
    const total = mins * 60 + secs;
    return {
      isTimestampQuery: true,
      targetSeconds: Number.isFinite(total) ? total : null,
      prefixQuery: cleaned,
    };
  }

  // Partial clock prefixes: e.g. "40:", "1:02:", "0:04", "40:5", "00:04:1"
  if (/^\d{1,3}:(?:\d{0,2}(?::\d{0,2})?)?$/.test(cleaned)) {
    return {
      isTimestampQuery: true,
      targetSeconds: null,
      prefixQuery: cleaned,
    };
  }

  // Plain seconds: e.g. "90" or "90s"
  const plainSecMatch = /^(\d+(?:\.\d+)?)s?$/i.exec(cleaned);
  if (plainSecMatch) {
    const secs = parseFloat(plainSecMatch[1]);
    if (Number.isFinite(secs) && secs >= 0) {
      return {
        isTimestampQuery: true,
        targetSeconds: secs,
        prefixQuery: null,
      };
    }
  }

  return { isTimestampQuery: false, targetSeconds: null, prefixQuery: null };
}

function buildFormattedCandidates(seg: Segment): string[] {
  const candidates = new Set<string>();
  const rawFmt = (seg.start_formatted || "").trim();
  if (rawFmt) {
    candidates.add(rawFmt);
    // Strip leading zero on single-digit hour, e.g. "01:02:15" -> "1:02:15"
    if (rawFmt.startsWith("0") && rawFmt.length > 2 && rawFmt[2] === ":") {
      candidates.add(rawFmt.slice(1));
    }
    // Strip "00:" hour prefix so "00:40:57" also exposes "40:57"
    if (rawFmt.startsWith("00:")) {
      const mmss = rawFmt.slice(3);
      candidates.add(mmss);
      if (mmss.startsWith("0") && mmss.length > 2 && mmss[2] === ":") {
        candidates.add(mmss.slice(1));
      }
    }
  }
  const shortFmt = formatSeconds(seg.start);
  candidates.add(shortFmt);
  return Array.from(candidates);
}

export function matchTranscriptSegments(
  segments: Segment[],
  rawQuery: string
): {
  parsed: ParsedTimestampSearch;
  matches: SegmentSearchMatch[];
  bestMatchKey: string | null;
} {
  const query = rawQuery.trim().toLowerCase();
  const parsed = parseTimestampSearchQuery(rawQuery);

  if (!query) {
    return {
      parsed,
      matches: segments.map((segment) => ({
        segment,
        key: `seg-${segment.id}-${segment.start}`,
        textMatch: false,
        formattedTimeMatch: false,
        spanTimeMatch: false,
        isTimestampMatch: false,
        isBestMatch: false,
      })),
      bestMatchKey: null,
    };
  }

  const maxTimelineEnd = segments.reduce((m, s) => Math.max(m, s.end, s.start), 0);
  const t = parsed.targetSeconds;
  const checkSpan = t !== null && segments.length > 0 && t >= 0 && t <= maxTimelineEnd + 0.5;

  let bestSpanKey: string | null = null;
  let bestFormattedKey: string | null = null;

  const preliminary: SegmentSearchMatch[] = [];

  for (let i = 0; i < segments.length; i++) {
    const segment = segments[i];
    const key = `seg-${segment.id}-${segment.start}`;
    const textMatch = segment.text.toLowerCase().includes(query);

    let formattedTimeMatch = false;
    if (parsed.prefixQuery) {
      const pLower = parsed.prefixQuery.toLowerCase();
      const fmts = buildFormattedCandidates(segment);
      formattedTimeMatch = fmts.some((f) => f.toLowerCase().includes(pLower));
    }

    let spanTimeMatch = false;
    if (checkSpan && t !== null) {
      const nextSeg = i + 1 < segments.length ? segments[i + 1] : null;
      const spanEnd = nextSeg
        ? Math.max(segment.start, nextSeg.start)
        : Math.max(segment.end, segment.start);
      if (nextSeg && nextSeg.start > segment.start) {
        spanTimeMatch = t >= segment.start && t < spanEnd;
      } else {
        spanTimeMatch = t >= segment.start && t <= Math.max(segment.end, segment.start);
      }
    }

    const isTimestampMatch = formattedTimeMatch || spanTimeMatch;
    if (textMatch || isTimestampMatch) {
      if (spanTimeMatch && bestSpanKey === null) {
        bestSpanKey = key;
      }
      if (formattedTimeMatch && bestFormattedKey === null) {
        bestFormattedKey = key;
      }
      preliminary.push({
        segment,
        key,
        textMatch,
        formattedTimeMatch,
        spanTimeMatch,
        isTimestampMatch,
        isBestMatch: false,
      });
    }
  }

  const bestMatchKey = bestSpanKey ?? bestFormattedKey;
  const matches = preliminary.map((m) => ({
    ...m,
    isBestMatch: bestMatchKey !== null && m.key === bestMatchKey,
  }));

  return { parsed, matches, bestMatchKey };
}
