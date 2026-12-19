import {
  devanagariToRomanHinglish,
  type CaptionStyleConfig,
  type ClipAspectRatio,
  type CustomCaptionCue,
  type LanguageMode,
  type Segment,
} from "../types";

export interface TimedWord {
  text: string;
  start: number;
  end: number;
}

const DEVANAGARI_RE = /[\u0900-\u097F]/;

export function roundTenths(val: number): number {
  if (!Number.isFinite(val)) return 0;
  return Math.round(val * 10) / 10;
}

export function getExportResolution(
  aspect: ClipAspectRatio,
  sourceWidth?: number,
  sourceHeight?: number
): { width: number; height: number } {
  if (aspect === "9:16" || aspect === "9:16+cam") {
    return { width: 1080, height: 1920 };
  }
  if (aspect === "1:1") {
    return { width: 1080, height: 1080 };
  }
  const w = sourceWidth && sourceWidth > 16 ? Math.floor(sourceWidth / 2) * 2 : 1920;
  const h = sourceHeight && sourceHeight > 16 ? Math.floor(sourceHeight / 2) * 2 : 1080;
  return { width: Math.max(2, w), height: Math.max(2, h) };
}

export function getFontSizeBounds(
  aspect: ClipAspectRatio,
  playResY: number
): { min: number; defaultSize: number; max: number } {
  if (aspect === "9:16" || aspect === "9:16+cam") {
    return { min: 28, defaultSize: 64, max: 84 };
  }
  if (aspect === "1:1") {
    return { min: 26, defaultSize: 54, max: 72 };
  }
  const defaultSize = Math.round(Math.min(76, Math.max(36, playResY * 0.054)));
  const min = Math.round(Math.min(36, Math.max(22, playResY * 0.025)));
  const max = Math.round(Math.min(108, Math.max(48, playResY * 0.078)));
  return { min, defaultSize, max };
}

export function computeSafeMargins(
  playResX: number,
  playResY: number
): { marginL: number; marginR: number; minMarginV: number } {
  const marginL = Math.max(24, Math.ceil(playResX * 0.08));
  const minMarginV = Math.max(20, Math.ceil(playResY * 0.06));
  return { marginL, marginR: marginL, minMarginV };
}

export function createDefaultCaptionStyle(
  aspect: ClipAspectRatio,
  playResY: number
): CaptionStyleConfig {
  const { defaultSize } = getFontSizeBounds(aspect, playResY);
  return {
    fontSize: defaultSize,
    bold: true,
    textColor: "#FFFFFF",
    outlineColor: "#000000",
    outlineWidth: 4,
    shadow: 2,
    backgroundBox: false,
    backgroundColor: "#000000",
    backgroundOpacity: 0.65,
    verticalPosition: 50,
  };
}

export function defaultWordsPerCueForAspect(aspect: ClipAspectRatio): number {
  return aspect === "9:16" || aspect === "9:16+cam" ? 3 : 5;
}

function endsWithPhrasePunct(word: string): boolean {
  const trimmed = word.replace(/["')\]]+$/, "");
  return (
    trimmed.endsWith(".") ||
    trimmed.endsWith("!") ||
    trimmed.endsWith("?") ||
    trimmed.endsWith("।") ||
    trimmed.endsWith("…") ||
    trimmed.endsWith(",")
  );
}

export function extractClipTimedWords(
  segments: Segment[],
  startSec: number,
  endSec: number,
  language: LanguageMode | string | null | undefined
): TimedWord[] {
  const clipDur = Math.max(0.5, endSec - startSec);
  const isHinglish = (language ?? "").trim().toLowerCase() === "hinglish";
  const words: TimedWord[] = [];

  for (const seg of segments) {
    if (seg.end <= startSec || seg.start >= endSec) continue;

    if (seg.words && seg.words.length > 0) {
      for (const w of seg.words) {
        if (w.end <= startSec || w.start >= endSec) continue;
        const raw = w.word.trim();
        const txt = isHinglish ? devanagariToRomanHinglish(raw) : raw;
        if (!txt) continue;
        const relS = Math.min(clipDur, Math.max(0, w.start - startSec));
        const relE = Math.min(clipDur, Math.max(relS + 0.08, w.end - startSec));
        if (relE > relS) {
          words.push({ text: txt, start: relS, end: relE });
        }
      }
    } else {
      const segText = isHinglish ? devanagariToRomanHinglish(seg.text) : seg.text;
      const tokens = segText.trim().split(/\s+/).filter(Boolean);
      if (tokens.length === 0) continue;
      const segDur = Math.max(0.1, seg.end - seg.start);
      const n = tokens.length;
      for (let i = 0; i < n; i++) {
        const ws = seg.start + (i / n) * segDur;
        const we = seg.start + ((i + 1) / n) * segDur;
        if (we <= startSec || ws >= endSec) continue;
        const relS = Math.min(clipDur, Math.max(0, ws - startSec));
        const relE = Math.min(clipDur, Math.max(relS + 0.08, we - startSec));
        if (relE > relS) {
          words.push({ text: tokens[i], start: relS, end: relE });
        }
      }
    }
  }

  words.sort((a, b) => a.start - b.start);
  return words;
}

export function chunkTimedWordsToCues(
  timedWords: TimedWord[],
  clipDuration: number,
  wordsPerCue: number
): CustomCaptionCue[] {
  if (timedWords.length === 0) return [];
  const clipDur = Math.max(0.5, clipDuration);
  const maxWords = Math.min(6, Math.max(2, Math.round(wordsPerCue)));
  const minWords = Math.max(1, Math.min(2, maxWords - 1));

  const cues: CustomCaptionCue[] = [];
  let chunk: TimedWord[] = [];
  let prevEnd = 0;

  for (let i = 0; i < timedWords.length; i++) {
    const w = timedWords[i];
    chunk.push(w);
    const isLast = i + 1 >= timedWords.length;
    const nextGap = isLast ? 0 : Math.max(0, timedWords[i + 1].start - w.end);
    const shouldFlush =
      isLast ||
      chunk.length >= maxWords ||
      nextGap > 0.45 ||
      (chunk.length >= minWords && (endsWithPhrasePunct(w.text) || nextGap > 0.35));

    if (shouldFlush && chunk.length > 0) {
      const cStart = roundTenths(Math.min(clipDur, Math.max(prevEnd, chunk[0].start)));
      const cEnd = roundTenths(
        Math.min(clipDur, Math.max(cStart + 0.2, chunk[chunk.length - 1].end))
      );
      if (cEnd > cStart) {
        cues.push({
          id: `cue-${cues.length + 1}-${Math.round(cStart * 10)}`,
          start: cStart,
          end: cEnd,
          text: chunk.map((tw) => tw.text).join(" "),
        });
        prevEnd = cEnd;
      }
      chunk = [];
    }
  }

  return cues;
}

export function clampCueTiming(
  cue: CustomCaptionCue,
  clipDuration: number
): CustomCaptionCue {
  const maxDur = Math.max(0.5, roundTenths(clipDuration));
  const start = roundTenths(Math.min(Math.max(0, cue.start), Math.max(0, maxDur - 0.1)));
  const end = roundTenths(Math.min(maxDur, Math.max(start + 0.1, cue.end)));
  return { ...cue, start, end };
}

export function splitCaptionCue(
  cue: CustomCaptionCue,
  clipDuration: number
): [CustomCaptionCue, CustomCaptionCue] {
  const clamped = clampCueTiming(cue, clipDuration);
  const dur = clamped.end - clamped.start;
  const words = clamped.text.trim().split(/\s+/).filter(Boolean);

  let firstText = clamped.text.trim();
  let secondText = clamped.text.trim();
  let ratio = 0.5;

  if (words.length >= 2) {
    const midWord = Math.ceil(words.length / 2);
    firstText = words.slice(0, midWord).join(" ");
    secondText = words.slice(midWord).join(" ");
    ratio = midWord / words.length;
  }

  let midTime = roundTenths(clamped.start + dur * ratio);
  if (midTime <= clamped.start) midTime = roundTenths(clamped.start + 0.1);
  if (midTime >= clamped.end) midTime = roundTenths(clamped.end - 0.1);
  midTime = Math.min(clamped.end, Math.max(clamped.start, midTime));

  const first: CustomCaptionCue = {
    id: `${clamped.id}-a-${Date.now().toString(36)}`,
    start: clamped.start,
    end: Math.max(roundTenths(clamped.start + 0.1), midTime),
    text: firstText,
  };
  const second: CustomCaptionCue = {
    id: `${clamped.id}-b-${Date.now().toString(36)}`,
    start: Math.min(roundTenths(clamped.end - 0.1), midTime),
    end: clamped.end,
    text: secondText,
  };

  return [clampCueTiming(first, clipDuration), clampCueTiming(second, clipDuration)];
}

function wrapLinesToMaxChars(
  rawText: string,
  maxChars: number,
  hardSplitLongWords: boolean
): string[] {
  const normalized = rawText
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .replace(/\\n/g, "\n");

  const outLines: string[] = [];
  for (const para of normalized.split("\n")) {
    const words = para.trim().split(/\s+/).filter(Boolean);
    if (words.length === 0) continue;
    let current = "";
    for (const w of words) {
      if (!current) {
        if (w.length <= maxChars || !hardSplitLongWords) {
          current = w;
        } else {
          for (let i = 0; i < w.length; i += Math.max(1, maxChars)) {
            const part = w.slice(i, i + Math.max(1, maxChars));
            if (current) outLines.push(current);
            current = part;
          }
        }
      } else if (current.length + 1 + w.length <= maxChars) {
        current = `${current} ${w}`;
      } else {
        outLines.push(current);
        if (w.length <= maxChars || !hardSplitLongWords) {
          current = w;
        } else {
          current = "";
          for (let i = 0; i < w.length; i += Math.max(1, maxChars)) {
            const part = w.slice(i, i + Math.max(1, maxChars));
            if (current) outLines.push(current);
            current = part;
          }
        }
      }
    }
    if (current) outLines.push(current);
  }
  return outLines;
}

export function wrapAndFitCaptionCue(
  rawText: string,
  style: CaptionStyleConfig,
  playResX: number,
  playResY: number
): {
  lines: string[];
  effectiveFontSize: number;
  hasDevanagari: boolean;
  marginL: number;
  marginR: number;
  minMarginV: number;
} {
  const hasDevanagari = DEVANAGARI_RE.test(rawText);
  const { marginL, marginR, minMarginV } = computeSafeMargins(playResX, playResY);
  const safeWidth = Math.max(120, playResX - marginL - marginR);
  const safeHeight = Math.max(120, playResY - minMarginV * 2);
  const outlinePad = Math.max(0, style.outlineWidth) * 2;
  const usableWidth = Math.max(80, safeWidth - outlinePad - 16);

  const charFactor = hasDevanagari ? 0.62 : style.bold ? 0.58 : 0.54;
  const maxWordFactor = hasDevanagari ? 0.68 : style.bold ? 0.64 : 0.6;

  const normalized = rawText
    .replace(/\r\n/g, "\n")
    .replace(/\r/g, "\n")
    .replace(/\\n/g, "\n");
  const longestWordChars = normalized
    .split(/\s+/)
    .reduce((m, w) => Math.max(m, w.length), 0);

  let fontSize = Math.max(12, Math.round(style.fontSize));
  while (fontSize > 14 && longestWordChars * (fontSize * maxWordFactor) > usableWidth) {
    fontSize = Math.max(14, fontSize - 2);
  }

  let chosenLines: string[] = [];
  let chosenFs = fontSize;

  while (true) {
    const maxChars = Math.max(6, Math.floor(usableWidth / (fontSize * charFactor)));
    const hardSplit = fontSize <= 16;
    const lines = wrapLinesToMaxChars(normalized, maxChars, hardSplit);
    const longestFits = lines.every((l) => l.length <= maxChars || hardSplit);
    const blockH = Math.max(1, lines.length) * fontSize * 1.28 + outlinePad;

    if ((lines.length <= 3 && longestFits && blockH <= safeHeight) || fontSize <= 12) {
      chosenLines = lines;
      chosenFs = fontSize;
      break;
    }
    const step = fontSize > 20 ? 2 : 1;
    fontSize = Math.max(12, fontSize - step);
  }

  return {
    lines: chosenLines,
    effectiveFontSize: chosenFs,
    hasDevanagari,
    marginL,
    marginR,
    minMarginV,
  };
}

export function computeVerticalAlignment(
  verticalPosition: number,
  playResY: number,
  minMarginV: number
): { mode: "top" | "center" | "bottom"; marginVPx: number } {
  const v = Number.isFinite(verticalPosition)
    ? Math.min(92, Math.max(8, verticalPosition))
    : 50;
  if (Math.abs(v - 50) < 1.5) {
    return { mode: "center", marginVPx: 0 };
  }
  const maxMv = Math.max(minMarginV, Math.round(playResY * 0.44));
  if (v < 50) {
    const mv = Math.min(maxMv, Math.max(minMarginV, Math.round(playResY * (v / 100))));
    return { mode: "top", marginVPx: mv };
  }
  const mv = Math.min(maxMv, Math.max(minMarginV, Math.round(playResY * ((100 - v) / 100))));
  return { mode: "bottom", marginVPx: mv };
}
