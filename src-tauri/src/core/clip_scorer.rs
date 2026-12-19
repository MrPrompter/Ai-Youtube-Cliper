use std::collections::HashSet;

use crate::models::{format_hms, AudioPeak, ClipCandidate, Segment};

const INITIAL_MIN_CLIP_SECS: f64 = 18.0;
const INITIAL_MAX_CLIP_SECS: f64 = 65.0;
const MORE_MIN_CLIP_SECS: f64 = 12.0;
const MORE_MAX_CLIP_SECS: f64 = 72.0;
const TARGET_CLIP_SECS: f64 = 38.0;
const MORE_BATCH_LIMIT: usize = 12;

const QUESTION_CUES: &[&str] = &[
    "what", "why", "how", "who", "when", "where", "which", "guess", "wonder",
    "kya", "kyu", "kyun", "kaise", "kaun", "kab", "kahan", "kaha", "kitna",
    "क्या", "क्यों", "कैसे", "कौन", "कब", "कहाँ", "किसलिए", "कितना", "क्योंकि",
];

const HOOK_CUES: &[&str] = &[
    "wait", "watch", "look", "listen", "imagine", "truth", "secret", "actually",
    "honestly", "literally", "nobody", "everyone", "never", "always", "stop",
    "believe", "realize", "bro", "bhai", "yaar", "arre", "dosto", "dekho",
    "suno", "ruko", "socho", "samjho", "batao", "btao", "sach", "matlab",
    "देखो", "सुनो", "रुको", "भाई", "यार", "अरे", "दोस्तों", "सोचो", "समझो",
    "बताओ", "बताता", "सच", "असली", "मतलब",
];

const NARRATIVE_ARC_CUES: &[&str] = &[
    "first", "then", "suddenly", "eventually", "finally", "turned", "because",
    "therefore", "however", "although", "instead", "meanwhile", "twist", "story",
    "happened", "reason", "but", "until", "before", "after",
    "phir", "tabhi", "achanak", "lekin", "magar", "isliye", "kyunki", "kahani",
    "scene", "baad", "pehle",
    "फिर", "तभी", "अचानक", "लेकिन", "मगर", "इसलिए", "क्योंकि", "कहानी",
    "हुआ", "बाद", "पहले", "मजा",
];

const INSIGHT_CUES: &[&str] = &[
    "mistake", "lesson", "rule", "tip", "trick", "hack", "strategy", "formula",
    "important", "remember", "problem", "solution", "learn", "learned", "advice",
    "difference", "avoid", "best", "worst", "point", "fact", "example",
    "tarika", "fayda", "nuksan", "galti", "wajah", "sabak", "niyam",
    "तरीका", "फायदा", "नुकसान", "गलती", "नियम", "कारण", "वजह", "सबक", "सीख",
    "जरूरी", "समस्या", "फर्क",
];

const REACTION_EMOTION_CUES: &[&str] = &[
    "insane", "crazy", "hilarious", "funny", "unbelievable", "unreal", "shocking",
    "brutal", "genius", "epic", "clutch", "omg", "wtf", "dead", "laugh", "love",
    "hate", "wow", "no", "damn", "wild", "weird", "scary",
    "khatarnak", "bawal", "mast", "zabardast", "kamaal", "wah", "maza", "op",
    "गजब", "कमाल", "खतरनाक", "मस्त", "जबरदस्त", "बवाल", "वाह", "अरे", "पागल",
];

const DISCOURSE_OPENERS: &[&str] = &[
    "so", "now", "wait", "look", "listen", "actually", "basically", "honestly",
    "anyway", "next", "another", "speaking", "remember", "here", "well", "okay",
    "toh", "ab", "dekho", "suno", "bhai", "yaar", "lekin", "acha", "chalo",
    "तो", "अब", "देखो", "सुनो", "भाई", "यार", "लेकिन", "अच्छा", "चलो", "अगर",
];

const STRICT_HINGLISH_MARKERS: &[&str] = &[
    "bhai", "bhaiya", "bhaiyo", "yaar", "arre", "arey", "kya", "kyu", "kyun", "kyon",
    "kaise", "kaisa", "kaisi", "kaun", "kab", "kahan", "kaha", "yahan", "wahan", "jahan",
    "dekho", "dekh", "matlab", "haan", "nahi", "nahin", "hoon", "toh", "phir", "tabhi",
    "achanak", "lekin", "magar", "isliye", "kyunki", "agar", "suno", "ruko", "socho",
    "samjho", "samajh", "batao", "btao", "sach", "mast", "bawal", "khatarnak", "zabardast",
    "kamaal", "maza", "mazaa", "maze", "galti", "tarika", "wajah", "kaaran", "fayda",
    "nuksan", "niyam", "samasya", "pehle", "baad", "dosto", "doston", "chalo", "accha",
    "acha", "acchi", "acche", "theek", "thik", "wala", "wali", "wale", "karo", "karna",
    "karte", "karta", "karti", "kiya", "diya", "liya", "aaya", "aayi", "aaye", "hain",
    "tha", "thi", "mein", "yeh", "woh", "bahut", "bohot", "jyada", "zyada", "thoda",
    "thodi", "thode", "kuch", "mera", "meri", "mere", "tera", "teri", "tere", "apna",
    "apni", "apne", "uska", "uski", "uske", "iska", "iski", "iske", "unka", "inka",
    "lagta", "lagti", "laga", "lagi", "lage", "gayi", "gaya", "gaye", "raha", "rahi",
    "rahe", "hoga", "hogi", "honge", "hota", "hoti", "hote", "hua", "hui", "hue",
    "hai", "hum", "humein", "tum", "tumhein", "aap", "aapko", "idhar", "udhar", "sab",
    "koi", "abhi", "kabhi", "sabhi", "sirf", "aur", "bhi", "bhaago", "maaro", "bachao",
    "khatam", "pagal", "zaroor", "shayad", "ekdam", "bilkul", "jaldi", "zindagi", "bolo",
    "nikal", "kitna", "kitne", "kitni", "aisa", "waisa", "jaisa",
];

const STREAMER_COMMENTARY_CUES: &[&str] = &[
    "chat", "stream", "streamer", "streaming", "subscribe", "subscribers", "subs",
    "superchat", "donate", "donation", "clip", "clipped", "guys", "bro", "bruh",
    "dude", "fam", "homie", "clutch", "clutched", "whiff", "whiffed", "choke",
    "choked", "noob", "bot", "bots", "hacker", "cheater", "aimbot", "wallhack",
    "camper", "camping", "lobby", "ranked", "rank", "teammate", "teammates",
    "randoms", "fps", "ping", "lag", "lagging", "glitch", "glitched", "bug",
    "bugged", "devs", "developers", "patch", "nerf", "buff", "respawn", "spawn",
    "spawning", "loot", "loadout", "headshot", "recoil", "hitbox", "webcam",
    "mic", "microphone", "keyboard", "mouse", "controller", "headset", "monitor",
    "discord", "youtube", "twitch", "gg", "ez", "op", "lol", "lmao", "wtf",
    "omg", "broski", "scene",
];

const STREAMER_PHRASES: &[&str] = &[
    "no way", "oh my god", "what the hell", "what the heck", "are you serious",
    "are you kidding", "let's go", "lets go", "i'm dead", "im dead", "we're cooked",
    "one hp", "one shot", "behind me", "on me", "my bad", "watch this", "look at this",
    "clip that", "clip it", "this game", "bro what", "wait what", "hold on",
];

const GAME_CUTSCENE_CUES: &[&str] = &[
    "commander", "soldier", "sergeant", "general", "captain", "lieutenant", "colonel",
    "admiral", "majesty", "highness", "emperor", "empress", "king", "queen", "lord",
    "oracle", "prophet", "prophecy", "kingdom", "realm", "empire", "throne",
    "dynasty", "legion", "battalion", "squadron", "regiment", "artifact", "relic",
    "sacred", "ancient", "ancients", "curse", "cursed", "ritual", "altar", "sanctuary",
    "cathedral", "destiny", "betrayal", "vengeance", "wrath", "oath", "pledge",
    "alliance", "treaty", "council", "senate", "mission", "objective", "objectives",
    "perimeter", "containment", "evacuate", "evacuation", "protocol", "sector",
    "extraction", "coordinates", "reinforcements", "waypoint", "checkpoint",
    "destabilizing", "destabilized", "personnel", "corridor", "classified", "operative",
    "briefing", "directive", "authorization", "override", "facility", "specimen",
    "anomaly", "breach", "quarantine", "radiation", "reactor", "vessel", "citadel",
    "fortress", "invaders", "traitor", "mortal", "immortal", "awakened", "slumber",
    "forged", "vanquish", "perish", "yield", "surrender", "begone", "farewell",
    "heed", "behold", "shall", "thou", "thee", "thy", "thine", "hath", "doth",
    "tutorial", "subtitles", "cutscene", "quest", "hostiles", "affirmative",
    "intercept", "transmission",
];

const GAME_CHARACTER_PHRASES: &[&str] = &[
    "mission failed", "mission accomplished", "mission parameters", "stand by",
    "copy that", "roger that", "over and out", "incoming transmission", "radio silence",
    "target eliminated", "hostiles detected", "containment field", "reactor core",
    "hull integrity", "system online", "for generations", "long ago", "our people",
    "we must not", "before it's too late", "you dare", "how dare you", "you will never",
    "you cannot escape", "the prophecy", "this realm", "our kingdom", "follow me to",
    "proceed to",
];

fn contains_devanagari(text: &str) -> bool {
    text.chars().any(|c| ('\u{0900}'..='\u{097F}').contains(&c))
}

fn has_hindi_or_hinglish_text(text: &str) -> bool {
    if contains_devanagari(text) {
        return true;
    }
    let tokens = tokenize_lower(text);
    tokens
        .iter()
        .any(|tok| STRICT_HINGLISH_MARKERS.contains(&tok.as_str()))
}

fn is_hindi_hinglish_dominant(segments: &[Segment]) -> bool {
    if segments.is_empty() {
        return false;
    }
    let hindi_count = segments
        .iter()
        .filter(|s| has_hindi_or_hinglish_text(&s.text))
        .count();
    hindi_count >= 3 || (segments.len() >= 4 && hindi_count * 100 >= segments.len() * 15)
}

fn count_phrase_hits(text: &str, phrases: &[&str]) -> usize {
    let lower = text.to_ascii_lowercase();
    phrases.iter().filter(|p| lower.contains(*p)).count()
}

fn count_segment_streamer_cues(text: &str) -> usize {
    let tokens = tokenize_lower(text);
    let cue_count = tokens
        .iter()
        .filter(|tok| STREAMER_COMMENTARY_CUES.contains(&tok.as_str()))
        .count();
    cue_count + count_phrase_hits(text, STREAMER_PHRASES)
}

fn count_segment_cutscene_cues(text: &str) -> usize {
    let tokens = tokenize_lower(text);
    let cue_count = tokens
        .iter()
        .filter(|tok| GAME_CUTSCENE_CUES.contains(&tok.as_str()))
        .count();
    cue_count + count_phrase_hits(text, GAME_CHARACTER_PHRASES)
}

fn has_speaker_brain_tags(segments: &[Segment]) -> bool {
    segments.iter().any(|s| s.is_streamer.is_some())
}

fn is_non_streamer_segment(seg: &Segment) -> bool {
    seg.is_streamer == Some(false)
}

fn segment_has_streamer_presence(seg: &Segment) -> bool {
    if let Some(is_str) = seg.is_streamer {
        return is_str;
    }
    has_hindi_or_hinglish_text(&seg.text) || count_segment_streamer_cues(&seg.text) > 0
}

fn segment_is_likely_game_character(seg: &Segment) -> bool {
    if seg.is_streamer == Some(false) {
        return true;
    }
    if seg.is_streamer == Some(true) {
        return false;
    }
    count_segment_cutscene_cues(&seg.text) >= 1 && !segment_has_streamer_presence(seg)
}

fn window_streamer_ratio(segs: &[&Segment]) -> f32 {
    if segs.is_empty() {
        return 0.0;
    }
    let count = segs.iter().filter(|s| segment_has_streamer_presence(s)).count();
    count as f32 / segs.len() as f32
}

fn window_game_character_ratio(segs: &[&Segment]) -> f32 {
    if segs.is_empty() {
        return 0.0;
    }
    let count = segs
        .iter()
        .filter(|s| segment_is_likely_game_character(s))
        .count();
    count as f32 / segs.len() as f32
}

fn window_has_streamer_presence(segs: &[&Segment]) -> bool {
    if segs.is_empty() {
        return false;
    }
    let opener_has_streamer = segs.iter().take(2).any(|s| segment_has_streamer_presence(s));
    let streamer_count = segs.iter().filter(|s| segment_has_streamer_presence(s)).count();
    opener_has_streamer && streamer_count * 2 >= segs.len()
}

struct RankedCandidate {
    rank_value: f32,
    uncovered_bonus: f32,
    script_signal: f32,
    max_peak: f32,
    clip: ClipCandidate,
}

/// Extracts script-analyzed clip candidates across the full transcript, combining
/// narrative structure, hooks, insights, natural sentence boundaries, and optional audio peaks.
pub fn generate_clip_candidates(
    segments: &[Segment],
    peaks: &[AudioPeak],
    total_duration: f64,
) -> Vec<ClipCandidate> {
    if segments.is_empty() {
        return Vec::new();
    }

    let media_end = total_duration.max(segments.last().map(|s| s.end).unwrap_or(0.0));
    if !media_end.is_finite() || media_end < 6.0 {
        return Vec::new();
    }

    // Scale maximum initial clips to media length instead of an artificial cap of 8
    let max_initial = ((media_end / 45.0).ceil() as usize).clamp(8, 36);

    let ranked = collect_ranked_candidates(
        segments,
        peaks,
        media_end,
        INITIAL_MIN_CLIP_SECS,
        INITIAL_MAX_CLIP_SECS,
        false,
        &[],
    );

    let mut selected: Vec<ClipCandidate> = Vec::new();
    for item in ranked {
        if item.rank_value < 22.0 && !selected.is_empty() {
            continue;
        }
        if overlaps_any(&item.clip, &selected, 0.35) {
            continue;
        }
        selected.push(item.clip);
        if selected.len() >= max_initial {
            break;
        }
    }

    // Always present clips in chronological order from start to end of the media
    selected.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.end_sec
                    .partial_cmp(&b.end_sec)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    selected
}

/// Discovers additional non-duplicate clips after the user has reviewed the initial set,
/// prioritizing uncovered script sections, calmer insights, and alternative segment cuts.
pub fn find_more_clip_candidates(
    segments: &[Segment],
    peaks: &[AudioPeak],
    total_duration: f64,
    existing_clips: &[ClipCandidate],
) -> Vec<ClipCandidate> {
    if segments.is_empty() {
        return Vec::new();
    }

    let media_end = total_duration.max(segments.last().map(|s| s.end).unwrap_or(0.0));
    if !media_end.is_finite() || media_end < 6.0 {
        return Vec::new();
    }

    let existing_ids: HashSet<&str> = existing_clips.iter().map(|c| c.id.as_str()).collect();

    let ranked = collect_ranked_candidates(
        segments,
        peaks,
        media_end,
        MORE_MIN_CLIP_SECS,
        MORE_MAX_CLIP_SECS,
        true,
        existing_clips,
    );

    let mut added: Vec<ClipCandidate> = Vec::new();
    for mut item in ranked {
        // Strict quality gate: never scrape low-value filler just to return more clips
        let base_quality = item.rank_value - item.uncovered_bonus;
        let meets_script_bar = item.script_signal >= 12.0
            || (item.script_signal >= 8.0 && item.max_peak >= 0.50);
        if base_quality < 34.0 || !meets_script_bar {
            continue;
        }
        // Avoid near-identical bounds or high overlap with previously surfaced clips
        if is_near_duplicate(&item.clip, existing_clips) {
            continue;
        }
        if overlaps_any(&item.clip, existing_clips, 0.48) {
            continue;
        }
        if overlaps_any(&item.clip, &added, 0.35) {
            continue;
        }

        if existing_ids.contains(item.clip.id.as_str()) {
            item.clip.id = format!("{}-{}", item.clip.id, existing_clips.len() + added.len() + 1);
        }

        added.push(item.clip);
        if added.len() >= MORE_BATCH_LIMIT {
            break;
        }
    }

    added.sort_by(|a, b| {
        a.start_sec
            .partial_cmp(&b.start_sec)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.end_sec
                    .partial_cmp(&b.end_sec)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
    });

    added
}

fn collect_ranked_candidates(
    segments: &[Segment],
    peaks: &[AudioPeak],
    media_end: f64,
    min_dur: f64,
    max_dur: f64,
    exhaustive_mode: bool,
    existing_clips: &[ClipCandidate],
) -> Vec<RankedCandidate> {
    let hindi_dominant = is_hindi_hinglish_dominant(segments);
    let speaker_tagged = has_speaker_brain_tags(segments);

    if media_end <= max_dur && existing_clips.is_empty() && !exhaustive_mode {
        if let Some(cand) = evaluate_window(
            segments,
            0,
            segments.len() - 1,
            peaks,
            media_end,
            existing_clips,
            hindi_dominant,
            speaker_tagged,
        ) {
            return vec![cand];
        }
    }

    let mut ranked: Vec<RankedCandidate> = Vec::new();
    let mut last_scanned_start = -100.0;
    let min_start_step = if exhaustive_mode { 3.0 } else { 5.5 };

    for start_idx in 0..segments.len() {
        if speaker_tagged && is_non_streamer_segment(&segments[start_idx]) {
            continue;
        }
        let seg_start = segments[start_idx].start;
        if !seg_start.is_finite() || seg_start < 0.0 || seg_start >= media_end {
            continue;
        }

        let clean_start = is_clean_start(segments, start_idx);
        let has_opener = starts_with_cue(&segments[start_idx].text, DISCOURSE_OPENERS)
            || has_any_cue(&segments[start_idx].text, HOOK_CUES)
            || has_any_cue(&segments[start_idx].text, QUESTION_CUES);

        if !exhaustive_mode && !clean_start && !has_opener && (seg_start - last_scanned_start) < min_start_step {
            continue;
        }
        if exhaustive_mode && !clean_start && (seg_start - last_scanned_start) < min_start_step {
            continue;
        }
        last_scanned_start = seg_start;

        // Explore natural closing endpoints from this start segment
        let mut best_for_start: Option<RankedCandidate> = None;
        let mut alt_short_for_start: Option<RankedCandidate> = None;

        for end_idx in start_idx..segments.len() {
            if speaker_tagged && is_non_streamer_segment(&segments[end_idx]) {
                continue;
            }
            let end_sec = segments[end_idx].end.min(media_end);
            let dur = end_sec - seg_start;
            if dur < min_dur {
                continue;
            }
            if dur > max_dur {
                break;
            }

            let clean_end = is_clean_end(segments, end_idx);
            let near_target = (dur - TARGET_CLIP_SECS).abs() <= 14.0;
            if !clean_end && !near_target && end_idx + 1 < segments.len() {
                continue;
            }

            if let Some(cand) = evaluate_window(
                segments,
                start_idx,
                end_idx,
                peaks,
                media_end,
                existing_clips,
                hindi_dominant,
                speaker_tagged,
            ) {
                if exhaustive_mode && dur <= 24.0 {
                    let replace = alt_short_for_start
                        .as_ref()
                        .is_none_or(|b| cand.rank_value > b.rank_value);
                    if replace {
                        alt_short_for_start = Some(cand);
                    }
                } else {
                    let replace = best_for_start
                        .as_ref()
                        .is_none_or(|b| cand.rank_value > b.rank_value);
                    if replace {
                        best_for_start = Some(cand);
                    }
                }
            }
        }

        if let Some(best) = best_for_start {
            ranked.push(best);
        }
        if let Some(short) = alt_short_for_start {
            ranked.push(short);
        }
    }

    ranked.sort_by(|a, b| {
        b.rank_value
            .partial_cmp(&a.rank_value)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    ranked
}

fn evaluate_window(
    segments: &[Segment],
    start_idx: usize,
    end_idx: usize,
    peaks: &[AudioPeak],
    media_end: f64,
    existing_clips: &[ClipCandidate],
    hindi_dominant: bool,
    speaker_tagged: bool,
) -> Option<RankedCandidate> {
    let raw_window_segs: Vec<&Segment> = segments[start_idx..=end_idx].iter().collect();
    if raw_window_segs.is_empty() {
        return None;
    }

    let start_sec = raw_window_segs.first()?.start.max(0.0);
    let end_sec = raw_window_segs.last()?.end.min(media_end).max(start_sec + 1.0);
    let duration_sec = (end_sec - start_sec).max(1.0);

    // Strictly exclude non-streamer (is_streamer == false) segments & cutscenes when voiceprint brain ran
    let window_segs: Vec<&Segment> = if speaker_tagged {
        if is_non_streamer_segment(raw_window_segs.first()?)
            || is_non_streamer_segment(raw_window_segs.last()?)
        {
            return None;
        }
        let non_streamer_count = raw_window_segs
            .iter()
            .filter(|s| is_non_streamer_segment(s))
            .count();
        let non_streamer_dur: f64 = raw_window_segs
            .iter()
            .filter(|s| is_non_streamer_segment(s))
            .map(|s| (s.end - s.start).max(0.0))
            .sum();
        if non_streamer_count > 1 || non_streamer_dur > duration_sec * 0.20 {
            return None;
        }
        let only_streamer: Vec<&Segment> = raw_window_segs
            .into_iter()
            .filter(|s| s.is_streamer == Some(true))
            .collect();
        if only_streamer.is_empty() {
            return None;
        }
        only_streamer
    } else {
        raw_window_segs
    };

    // Filter out pure-English in-game cutscenes/NPC dialogue when session is Hindi/Hinglish dominant
    if hindi_dominant && !speaker_tagged && !window_has_streamer_presence(&window_segs) {
        return None;
    }

    let total_words: usize = window_segs.iter().map(|s| count_words_in_segment(s)).sum();
    if total_words < 10 {
        return None;
    }

    let speech_time: f64 = window_segs
        .iter()
        .map(|s| (s.end - s.start).max(0.0))
        .sum::<f64>()
        .min(duration_sec);
    let continuity = (speech_time / duration_sec) as f32;
    if continuity < 0.25 {
        return None;
    }

    let diversity = lexical_diversity(&window_segs);
    if diversity < 0.24 && total_words > 18 {
        return None;
    }

    let words_per_sec = (total_words as f64 / duration_sec) as f32;

    // 1. Opening Hook (first 2 segments)
    let opening_segs = &window_segs[..window_segs.len().min(2)];
    let opening_questions = count_cue_hits(opening_segs, QUESTION_CUES) + count_char_hits(opening_segs, '?');
    let opening_hooks = count_cue_hits(opening_segs, HOOK_CUES);
    let opening_opener = if starts_with_cue(&opening_segs[0].text, DISCOURSE_OPENERS) {
        1
    } else {
        0
    };
    let opening_score =
        ((opening_questions * 6 + opening_hooks * 5 + opening_opener * 4) as f32).min(24.0);

    // 2. Narrative Arc (setup -> progression -> payoff/contrast)
    let arc_hits = count_cue_hits(&window_segs, NARRATIVE_ARC_CUES);
    let mid = (window_segs.len() / 2).max(1);
    let first_half = &window_segs[..mid];
    let second_half = &window_segs[mid..];
    let has_setup = count_cue_hits(first_half, QUESTION_CUES) > 0
        || count_cue_hits(first_half, HOOK_CUES) > 0
        || count_char_hits(first_half, '?') > 0;
    let has_payoff = count_cue_hits(second_half, REACTION_EMOTION_CUES) > 0
        || count_cue_hits(second_half, INSIGHT_CUES) > 0
        || count_char_hits(second_half, '!') > 0;
    let setup_payoff_bonus = if has_setup && has_payoff { 10.0 } else { 0.0 };
    let narrative_score = ((arc_hits as f32) * 3.5).min(16.0) + setup_payoff_bonus;

    // 3. Insight / Value / Substantive Content
    let insight_hits = count_cue_hits(&window_segs, INSIGHT_CUES);
    let insight_score = ((insight_hits as f32) * 4.5).min(16.0);

    // 4. Reaction / Emotional Impact
    let reaction_hits = count_cue_hits(&window_segs, REACTION_EMOTION_CUES);
    let exclaim_hits = count_char_hits(&window_segs, '!');
    let reaction_score = ((reaction_hits * 4 + exclaim_hits * 3) as f32).min(16.0);

    // 5. Boundary Cleanliness (starts & ends on full thought)
    let clean_start = is_clean_start(segments, start_idx);
    let clean_end = is_clean_end(segments, end_idx);
    let boundary_score = match (clean_start, clean_end) {
        (true, true) => 12.0,
        (true, false) | (false, true) => 6.0,
        (false, false) => 0.0,
    };

    // 6. Cadence & Substance
    let cadence_score = if (1.6..=3.8).contains(&words_per_sec) {
        10.0
    } else if (1.1..=4.4).contains(&words_per_sec) {
        6.0
    } else {
        2.0
    };
    let substance_score = (continuity * 8.0) + (diversity * 8.0);

    // 7. Duration sweet spot
    let duration_score = if (24.0..=52.0).contains(&duration_sec) {
        8.0
    } else if (15.0..=65.0).contains(&duration_sec) {
        5.0
    } else {
        2.0
    };

    // 8. Audio Peak Bonus (weighted by acoustic streamer-mic confidence when available)
    let window_peaks: Vec<&AudioPeak> = peaks
        .iter()
        .filter(|p| p.timestamp_sec >= start_sec && p.timestamp_sec <= end_sec)
        .collect();
    let max_peak = window_peaks
        .iter()
        .map(|p| match p.streamer_confidence {
            Some(c) if c < 0.35 => p.intensity * c,
            _ => p.intensity,
        })
        .fold(0.0f32, f32::max);
    let conf_samples: Vec<f32> = window_peaks
        .iter()
        .filter_map(|p| p.streamer_confidence)
        .collect();
    let avg_peak_streamer_conf = if conf_samples.is_empty() {
        None
    } else {
        Some(conf_samples.iter().sum::<f32>() / conf_samples.len() as f32)
    };
    let peak_bonus = (max_peak * 12.0) + ((window_peaks.len() as f32 - 1.0).max(0.0) * 2.5).min(6.0);

    // 9. Prioritize uncovered gaps when finding more clips
    let uncovered_bonus = if existing_clips.is_empty() {
        0.0
    } else {
        let max_ov = max_overlap_ratio_raw(start_sec, end_sec, existing_clips);
        if max_ov < 0.05 {
            16.0
        } else if max_ov < 0.25 {
            8.0
        } else {
            0.0
        }
    };

    let streamer_ratio = window_streamer_ratio(&window_segs);
    let game_char_ratio = window_game_character_ratio(&window_segs);
    let total_streamer_hits: usize = window_segs
        .iter()
        .map(|s| count_segment_streamer_cues(&s.text))
        .sum();
    let total_cutscene_hits: usize = window_segs
        .iter()
        .map(|s| count_segment_cutscene_cues(&s.text))
        .sum();
    let script_signal = opening_score + narrative_score + insight_score + reaction_score;

    let opener_is_game_character = window_segs
        .iter()
        .take(2)
        .all(|s| !segment_has_streamer_presence(s))
        && window_segs
            .iter()
            .take(2)
            .any(|s| segment_is_likely_game_character(s));

    // Filter out scripted NPC / game character audio moments across both English and Hindi/Hinglish streams
    if opener_is_game_character {
        return None;
    }
    if total_cutscene_hits >= 2
        && total_streamer_hits == 0
        && (!hindi_dominant || streamer_ratio < 0.35)
    {
        return None;
    }
    if game_char_ratio >= 0.40 && (total_streamer_hits == 0 || total_cutscene_hits > total_streamer_hits) {
        return None;
    }
    if total_cutscene_hits >= 1
        && total_streamer_hits == 0
        && avg_peak_streamer_conf.is_some_and(|c| c < 0.48)
    {
        return None;
    }
    if avg_peak_streamer_conf.is_some_and(|c| c < 0.35)
        && total_streamer_hits == 0
        && !hindi_dominant
    {
        return None;
    }

    // Require a genuine streamer/creator moment (hook, reaction, insight, story arc, or vocal peak)
    let is_clip_worthy = script_signal >= 10.0
        || max_peak >= 0.40
        || (streamer_ratio >= 0.50 && script_signal >= 4.0)
        || total_streamer_hits >= 2;
    if !is_clip_worthy {
        return None;
    }

    let streamer_density_bonus = if hindi_dominant {
        streamer_ratio * 14.0
    } else {
        streamer_ratio * 10.0
    } + (total_streamer_hits as f32 * 3.0).min(9.0)
        + avg_peak_streamer_conf.map_or(0.0, |c| if c >= 0.65 { 5.0 } else { 0.0 });
    let cutscene_penalty = (total_cutscene_hits as f32 * 6.0).min(18.0);

    let rank_value = opening_score
        + narrative_score
        + insight_score
        + reaction_score
        + boundary_score
        + cadence_score
        + substance_score
        + duration_score
        + peak_bonus
        + uncovered_bonus
        + streamer_density_bonus
        - cutscene_penalty;

    // Build human-readable semantic tags (strictly NO numeric scores or percentages)
    let mut hook_tags: Vec<String> = Vec::new();
    if total_streamer_hits >= 1
        || (hindi_dominant && streamer_ratio >= 0.75)
        || avg_peak_streamer_conf.is_some_and(|c| c >= 0.75)
    {
        hook_tags.push("Streamer Moment".to_string());
    }
    if opening_questions > 0 {
        hook_tags.push("Question / Setup".to_string());
    }
    if opening_hooks > 0 {
        hook_tags.push("Opening Hook".to_string());
    }
    if has_setup && has_payoff || arc_hits >= 2 {
        hook_tags.push("Story Arc".to_string());
    }
    if insight_hits >= 1 {
        hook_tags.push("Key Insight".to_string());
    }
    if reaction_hits >= 1 || exclaim_hits >= 1 {
        hook_tags.push("Reaction / Punchline".to_string());
    }
    if max_peak >= 0.45 {
        hook_tags.push("High Energy".to_string());
    }
    if words_per_sec >= 2.6 {
        hook_tags.push("Fast Paced".to_string());
    }
    if clean_start && clean_end {
        hook_tags.push("Complete Thought".to_string());
    }
    if hook_tags.is_empty() {
        if duration_sec < 22.0 {
            hook_tags.push("Quick Hit".to_string());
        } else {
            hook_tags.push("Script Moment".to_string());
        }
    }
    hook_tags.truncate(3);

    let title = build_catchy_hook_title(&window_segs, start_sec);
    let preview_text = build_preview_text(&window_segs, 320);

    let s_round = (start_sec * 10.0).round() / 10.0;
    let e_round = (end_sec * 10.0).round() / 10.0;
    let d_round = ((end_sec - start_sec) * 10.0).round() / 10.0;

    Some(RankedCandidate {
        rank_value,
        uncovered_bonus,
        script_signal,
        max_peak,
        clip: ClipCandidate {
            id: format!(
                "clip-{}-{}",
                (s_round * 10.0).round() as u64,
                (e_round * 10.0).round() as u64
            ),
            title,
            peak_energy: max_peak,
            words_per_sec,
            start_sec: s_round,
            end_sec: e_round,
            duration_sec: d_round,
            preview_text,
            hook_tags,
        },
    })
}

#[allow(dead_code)]
fn build_whole_or_chunk_fallback(
    segments: &[Segment],
    peaks: &[AudioPeak],
    media_end: f64,
    existing_clips: &[ClipCandidate],
) -> Vec<ClipCandidate> {
    if segments.is_empty() {
        return Vec::new();
    }
    if let Some(whole) = evaluate_window(segments, 0, segments.len() - 1, peaks, media_end, existing_clips, false, has_speaker_brain_tags(segments)) {
        if !overlaps_any(&whole.clip, existing_clips, 0.5) {
            return vec![whole.clip];
        }
    }
    Vec::new()
}

fn max_overlap_ratio_raw(start_a: f64, end_a: f64, others: &[ClipCandidate]) -> f64 {
    let dur_a = (end_a - start_a).max(1.0);
    others
        .iter()
        .map(|existing| {
            let inter_start = start_a.max(existing.start_sec);
            let inter_end = end_a.min(existing.end_sec);
            let inter = (inter_end - inter_start).max(0.0);
            let min_dur = dur_a.min(existing.duration_sec).max(1.0);
            inter / min_dur
        })
        .fold(0.0f64, f64::max)
}

fn overlaps_any(cand: &ClipCandidate, selected: &[ClipCandidate], max_ratio: f64) -> bool {
    max_overlap_ratio_raw(cand.start_sec, cand.end_sec, selected) > max_ratio
}

fn is_near_duplicate(cand: &ClipCandidate, existing: &[ClipCandidate]) -> bool {
    existing.iter().any(|e| {
        e.id == cand.id
            || ((e.start_sec - cand.start_sec).abs() < 4.0 && (e.end_sec - cand.end_sec).abs() < 4.0)
    })
}

fn is_sentence_end(text: &str) -> bool {
    let trimmed = text.trim().trim_end_matches(&['"', '\'', ')', ']', ' '][..]);
    trimmed.ends_with('.')
        || trimmed.ends_with('!')
        || trimmed.ends_with('?')
        || trimmed.ends_with('।')
        || trimmed.ends_with('…')
}

fn is_clean_start(segments: &[Segment], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let gap = (segments[idx].start - segments[idx - 1].end).max(0.0);
    gap >= 0.65 || is_sentence_end(&segments[idx - 1].text)
}

fn is_clean_end(segments: &[Segment], idx: usize) -> bool {
    if idx + 1 >= segments.len() {
        return true;
    }
    let gap = (segments[idx + 1].start - segments[idx].end).max(0.0);
    gap >= 0.55 || is_sentence_end(&segments[idx].text)
}

fn count_words_in_segment(seg: &Segment) -> usize {
    if !seg.words.is_empty() {
        seg.words.len()
    } else {
        seg.text.split_whitespace().count()
    }
}

fn tokenize_lower(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|c: char| c.is_whitespace() || matches!(c, ',' | '.' | '!' | '?' | '।' | '"' | '\'' | '(' | ')' | ':' | ';' | '-' | '—' | '…'))
        .filter(|tok| !tok.is_empty())
        .map(|s| s.to_string())
        .collect()
}

fn starts_with_cue(text: &str, cues: &[&str]) -> bool {
    tokenize_lower(text)
        .first()
        .is_some_and(|tok| cues.contains(&tok.as_str()))
}

fn has_any_cue(text: &str, cues: &[&str]) -> bool {
    tokenize_lower(text)
        .iter()
        .any(|tok| cues.contains(&tok.as_str()))
}

fn count_cue_hits(segs: &[&Segment], cues: &[&str]) -> usize {
    let mut hits = HashSet::new();
    for seg in segs {
        for tok in tokenize_lower(&seg.text) {
            if cues.contains(&tok.as_str()) {
                hits.insert(tok);
            }
        }
    }
    hits.len()
}

fn count_char_hits(segs: &[&Segment], ch: char) -> usize {
    segs.iter().filter(|s| s.text.contains(ch)).count()
}

fn lexical_diversity(segs: &[&Segment]) -> f32 {
    let mut total = 0usize;
    let mut unique = HashSet::new();
    for seg in segs {
        for tok in tokenize_lower(&seg.text) {
            if tok.chars().count() >= 2 {
                total += 1;
                unique.insert(tok);
            }
        }
    }
    if total == 0 {
        return 0.0;
    }
    unique.len() as f32 / total as f32
}

fn build_preview_text(segs: &[&Segment], max_chars: usize) -> String {
    let combined = segs
        .iter()
        .map(|s| s.text.trim())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if combined.chars().count() <= max_chars {
        return combined;
    }
    let mut out = String::new();
    for word in combined.split_whitespace() {
        let next_len = out.chars().count() + word.chars().count() + 1;
        if next_len > max_chars {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(word);
    }
    if out.is_empty() {
        combined.chars().take(max_chars).collect()
    } else {
        out.push_str("...");
        out
    }
}

fn is_devanagari_char(c: char) -> bool {
    ('\u{0900}'..='\u{097F}').contains(&c)
}

fn devanagari_word_lookup(word: &str) -> Option<&'static str> {
    match word {
        "मैं" => Some("main"), "में" => Some("mein"), "हूँ" | "हूं" => Some("hoon"),
        "है" => Some("hai"), "हैं" => Some("hain"), "हो" => Some("ho"),
        "था" => Some("tha"), "थी" => Some("thi"), "थे" => Some("the"),
        "हाँ" | "हां" => Some("haan"), "नहीं" | "नही" => Some("nahin"), "ना" => Some("na"),
        "क्या" => Some("kya"), "क्यों" => Some("kyun"), "क्योंकि" => Some("kyunki"),
        "कैसे" => Some("kaise"), "कहाँ" | "कहां" => Some("kahan"),
        "यहाँ" | "यहां" => Some("yahan"), "वहाँ" | "वहां" => Some("wahan"),
        "कौन" => Some("kaun"), "कब" => Some("kab"), "और" => Some("aur"),
        "भी" => Some("bhi"), "अभी" => Some("abhi"), "कभी" => Some("kabhi"),
        "ये" => Some("ye"), "यह" => Some("yeh"), "वो" => Some("wo"), "वह" => Some("woh"),
        "तो" => Some("toh"), "ही" => Some("hi"), "पर" => Some("par"), "पे" => Some("pe"),
        "से" => Some("se"), "ने" => Some("ne"), "को" => Some("ko"), "का" => Some("ka"),
        "के" => Some("ke"), "की" => Some("ki"), "कि" => Some("ki"),
        "हम" => Some("hum"), "तुम" => Some("tum"), "आप" => Some("aap"),
        "मेरा" => Some("mera"), "मेरी" => Some("meri"), "मेरे" => Some("mere"),
        "भाई" => Some("bhai"), "यार" => Some("yaar"), "अरे" => Some("arre"),
        "दोस्तों" => Some("dosto"), "दोस्त" => Some("dost"), "लोग" => Some("log"),
        "देखो" => Some("dekho"), "देख" => Some("dekh"), "सुनो" => Some("suno"),
        "रुको" => Some("ruko"), "चलो" => Some("chalo"), "बोलो" => Some("bolo"),
        "करो" => Some("karo"), "करना" => Some("karna"), "किया" => Some("kiya"),
        "दिया" => Some("diya"), "लिया" => Some("liya"), "गया" => Some("gaya"),
        "गई" | "गयी" => Some("gayi"), "रहा" => Some("raha"), "रही" => Some("rahi"),
        "रहे" => Some("rahe"), "होगा" => Some("hoga"), "हुआ" => Some("hua"),
        "अच्छा" => Some("accha"), "अच्छी" => Some("acchi"), "ठीक" => Some("theek"),
        "बहुत" => Some("bahut"), "ज्यादा" | "ज़्यादा" => Some("zyada"),
        "लेकिन" => Some("lekin"), "मगर" => Some("magar"), "अगर" => Some("agar"),
        "फिर" => Some("phir"), "अचानक" => Some("achanak"), "इसलिए" => Some("isliye"),
        "पहले" => Some("pehle"), "बाद" => Some("baad"), "सिर्फ" => Some("sirf"),
        "बस" => Some("bas"), "बिल्कुल" => Some("bilkul"), "एकदम" => Some("ekdam"),
        "मतलब" => Some("matlab"), "सच" => Some("sach"), "पता" => Some("pata"),
        "सही" => Some("sahi"), "गलत" => Some("galat"), "गलती" => Some("galti"),
        "तरीका" => Some("tarika"), "वजह" => Some("wajah"), "कारण" => Some("kaaran"),
        "फायदा" => Some("fayda"), "नुकसान" => Some("nuksan"), "नियम" => Some("niyam"),
        "मजा" | "मज़ा" => Some("maza"), "खतरनाक" => Some("khatarnak"),
        "जबरदस्त" | "ज़बरदस्त" => Some("zabardast"), "कमाल" => Some("kamaal"),
        "बवाल" => Some("bawal"), "मस्त" => Some("mast"), "पागल" => Some("pagal"),
        "जरूरी" => Some("zaroori"), "बात" => Some("baat"), "असली" => Some("asli"),
        "किस्सा" => Some("kissa"), "सब" => Some("sab"), "कुछ" => Some("kuch"),
        "बदल" => Some("badal"), "ध्यान" => Some("dhyan"), "हमेशा" => Some("hamesha"),
        "रखो" => Some("rakho"), "होता" => Some("hota"),
        _ => None,
    }
}

fn indep_vowel(c: char) -> Option<&'static str> {
    match c {
        'अ' => Some("a"), 'आ' => Some("aa"), 'इ' => Some("i"), 'ई' => Some("ee"),
        'उ' => Some("u"), 'ऊ' => Some("oo"), 'ऋ' => Some("ri"), 'ए' => Some("e"),
        'ऐ' => Some("ai"), 'ओ' => Some("o"), 'औ' => Some("au"), 'ऑ' => Some("o"),
        'ऍ' => Some("e"),
        _ => None,
    }
}

fn matra_str(c: char) -> Option<&'static str> {
    match c {
        'ा' => Some("a"), 'ि' => Some("i"), 'ी' => Some("ee"), 'ु' => Some("u"),
        'ू' => Some("oo"), 'ृ' => Some("ri"), 'े' => Some("e"), 'ै' => Some("ai"),
        'ो' => Some("o"), 'ौ' => Some("au"), 'ॉ' => Some("o"), 'ॅ' => Some("e"),
        _ => None,
    }
}

fn consonant_str(c: char) -> Option<&'static str> {
    match c {
        'क' => Some("k"), 'ख' => Some("kh"), 'ग' => Some("g"), 'घ' => Some("gh"), 'ङ' => Some("ng"),
        'च' => Some("ch"), 'छ' => Some("chh"), 'ज' => Some("j"), 'झ' => Some("jh"), 'ञ' => Some("ny"),
        'ट' => Some("t"), 'ठ' => Some("th"), 'ड' => Some("d"), 'ढ' => Some("dh"), 'ण' => Some("n"),
        'त' => Some("t"), 'थ' => Some("th"), 'द' => Some("d"), 'ध' => Some("dh"), 'न' => Some("n"),
        'प' => Some("p"), 'फ' => Some("ph"), 'ब' => Some("b"), 'भ' => Some("bh"), 'म' => Some("m"),
        'य' => Some("y"), 'र' => Some("r"), 'ल' => Some("l"), 'व' => Some("v"),
        'श' => Some("sh"), 'ष' => Some("sh"), 'स' => Some("s"), 'ह' => Some("h"), 'ळ' => Some("l"),
        _ => None,
    }
}

fn transliterate_devanagari_span(word: &str) -> String {
    if let Some(direct) = devanagari_word_lookup(word) {
        return direct.to_string();
    }
    #[derive(Clone)]
    enum Unit {
        V(&'static str),
        C(&'static str),
        CHal(&'static str),
        CV(&'static str, &'static str),
        Nasal(&'static str),
        Other(char),
    }

    let chars: Vec<char> = word.chars().collect();
    let n = chars.len();
    let mut units = Vec::with_capacity(n);
    let mut i = 0;

    while i < n {
        let ch = chars[i];
        if let Some(v) = indep_vowel(ch) {
            units.push(Unit::V(v));
            i += 1;
        } else if let Some(mut base) = consonant_str(ch) {
            i += 1;
            if i < n && chars[i] == '़' {
                base = match ch {
                    'क' => "q", 'ज' => "z", 'फ' => "f",
                    _ => base,
                };
                i += 1;
            }
            if i < n && chars[i] == '्' {
                units.push(Unit::CHal(base));
                i += 1;
            } else if i < n {
                if let Some(m) = matra_str(chars[i]) {
                    units.push(Unit::CV(base, m));
                    i += 1;
                } else {
                    units.push(Unit::C(base));
                }
            } else {
                units.push(Unit::C(base));
            }
        } else if ch == 'ं' || ch == 'ँ' {
            let next_c = chars.get(i + 1).copied();
            let nasal = if ch == 'ं' && matches!(next_c, Some('प' | 'फ' | 'ब' | 'भ' | 'म')) {
                "m"
            } else {
                "n"
            };
            units.push(Unit::Nasal(nasal));
            i += 1;
        } else if ch == 'ः' {
            units.push(Unit::Nasal("h"));
            i += 1;
        } else if ch == '।' || ch == '॥' {
            units.push(Unit::Other('.'));
            i += 1;
        } else if ('०'..='९').contains(&ch) {
            let digit = char::from_u32(('0' as u32) + (ch as u32 - '०' as u32)).unwrap_or(ch);
            units.push(Unit::Other(digit));
            i += 1;
        } else {
            i += 1;
        }
    }

    let mut out = String::new();
    let m = units.len();
    for (idx, u) in units.iter().enumerate() {
        match u {
            Unit::V(v) | Unit::Nasal(v) | Unit::CHal(v) => out.push_str(v),
            Unit::CV(b, v) => {
                out.push_str(b);
                out.push_str(v);
            }
            Unit::Other(c) => out.push(*c),
            Unit::C(b) => {
                let is_last = idx + 1 == m
                    || (idx + 2 == m && matches!(units[m - 1], Unit::Nasal(_) | Unit::Other(_)));
                let prev_hal = idx > 0 && matches!(units[idx - 1], Unit::CHal(_));
                let prev_vowel = idx > 0 && matches!(units[idx - 1], Unit::V(_) | Unit::CV(_, _) | Unit::C(_));
                let next_cv = idx + 1 < m && matches!(units[idx + 1], Unit::CV(_, _));
                let drop_schwa = (is_last && m > 1 && !prev_hal)
                    || (idx > 0 && idx + 1 < m && prev_vowel && !prev_hal && next_cv);
                out.push_str(b);
                if !drop_schwa {
                    out.push('a');
                }
            }
        }
    }
    out
}

/// Deterministic zero-VRAM Devanagari-to-Roman Hinglish transliterator preserving English words.
pub fn devanagari_to_roman_hinglish(text: &str) -> String {
    if !text.chars().any(is_devanagari_char) {
        return text.replace(['।', '॥'], ".");
    }
    let mut out = String::with_capacity(text.len());
    let mut span = String::new();
    let mut span_is_dev: Option<bool> = None;

    for ch in text.chars() {
        let is_dev = is_devanagari_char(ch) && ch != '।' && ch != '॥';
        match span_is_dev {
            Some(prev) if prev == is_dev => span.push(ch),
            Some(prev) => {
                if prev {
                    out.push_str(&transliterate_devanagari_span(&span));
                } else {
                    out.push_str(&span.replace(['।', '॥'], "."));
                }
                span.clear();
                span.push(ch);
                span_is_dev = Some(is_dev);
            }
            None => {
                span.push(ch);
                span_is_dev = Some(is_dev);
            }
        }
    }
    if !span.is_empty() {
        if span_is_dev == Some(true) {
            out.push_str(&transliterate_devanagari_span(&span));
        } else {
            out.push_str(&span.replace(['।', '॥'], "."));
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Fallback helper that Roman-converts saved transcript segments for Hinglish viewing/export
/// without altering any segment or word timestamps.
pub fn convert_segments_to_hinglish(segments: &[Segment]) -> Vec<Segment> {
    segments
        .iter()
        .map(|seg| {
            let mut next = seg.clone();
            if next.text.chars().any(|c| is_devanagari_char(c) || c == '।' || c == '॥') {
                next.text = devanagari_to_roman_hinglish(&next.text);
            }
            for w in &mut next.words {
                if w.word.chars().any(|c| is_devanagari_char(c) || c == '।' || c == '॥') {
                    let had_leading_space = w.word.starts_with(char::is_whitespace);
                    let converted = devanagari_to_roman_hinglish(w.word.trim());
                    w.word = if had_leading_space && !converted.is_empty() {
                        format!(" {}", converted)
                    } else {
                        converted
                    };
                }
            }
            next
        })
        .collect()
}

fn build_catchy_hook_title(segs: &[&Segment], start_sec: f64) -> String {
    let streamer_only: Vec<&Segment> = segs
        .iter()
        .copied()
        .filter(|s| s.is_streamer == Some(true))
        .collect();
    let candidates: &[&Segment] = if streamer_only.is_empty() {
        segs
    } else {
        &streamer_only
    };

    let best_seg = candidates
        .iter()
        .copied()
        .max_by(|a, b| {
            let score_line = |s: &Segment| -> f32 {
                let words_cnt = s.text.split_whitespace().count();
                let len_bonus = if words_cnt >= 3 { 8.0 } else { 0.0 };
                let voice_bonus = s.streamer_score.unwrap_or(0.5) * 12.0;
                let hook_bonus = if has_any_cue(&s.text, HOOK_CUES) { 5.0 } else { 0.0 };
                let q_bonus = if has_any_cue(&s.text, QUESTION_CUES) || s.text.contains('?') { 5.0 } else { 0.0 };
                let react_bonus = if has_any_cue(&s.text, REACTION_EMOTION_CUES) || s.text.contains('!') { 4.0 } else { 0.0 };
                len_bonus + voice_bonus + hook_bonus + q_bonus + react_bonus
            };
            score_line(a)
                .partial_cmp(&score_line(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .or_else(|| candidates.first().copied());

    if let Some(seg) = best_seg {
        let readable = devanagari_to_roman_hinglish(&seg.text);
        let words: Vec<&str> = readable.split_whitespace().take(9).collect();
        if !words.is_empty() {
            let mut raw = words.join(" ");
            raw = raw.trim_matches(|c: char| c == ',' || c == '.').to_string();
            if readable.split_whitespace().count() > 9 {
                raw.push_str("...");
            }
            return raw;
        }
    }

    format!("Clip @ {}", format_hms(start_sec))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Word;

    fn make_seg(id: usize, start: f64, end: f64, text: &str) -> Segment {
        let words: Vec<Word> = text
            .split_whitespace()
            .enumerate()
            .map(|(i, w)| {
                let step = (end - start) / text.split_whitespace().count().max(1) as f64;
                Word {
                    word: format!(" {}", w),
                    start: start + i as f64 * step,
                    end: start + (i + 1) as f64 * step,
                    start_formatted: None,
                    end_formatted: None,
                    probability: Some(0.95),
                }
            })
            .collect();

        Segment {
            id,
            start,
            end,
            start_formatted: format_hms(start),
            end_formatted: format_hms(end),
            text: text.to_string(),
            words,
            is_streamer: None,
            streamer_score: None,
        }
    }

    #[test]
    fn test_script_sense_finds_clips_without_audio_peaks_and_finds_more() {
        let segments = vec![
            make_seg(1, 0.0, 10.0, "Intro guys welcome back to the stream today."),
            make_seg(2, 11.0, 22.0, "Wait bro kya crazy mistake most people make every single day?"),
            make_seg(3, 22.0, 34.0, "Look at the actual reason why that strategy fails in real life!"),
            make_seg(4, 35.0, 48.0, "Let me explain the exact rule that fixes it."),
            make_seg(5, 50.0, 62.0, "Second topic starts here with a brand new story."),
            make_seg(6, 62.0, 74.0, "Suddenly everything changed when he asked what happened next!"),
            make_seg(7, 74.0, 88.0, "Because honestly nobody expected that plot twist at the end."),
            make_seg(8, 92.0, 106.0, "देखो भाई असली बात ये है कि लोग गलती कहाँ करते हैं?"),
            make_seg(9, 106.0, 120.0, "क्योंकि तरीका सही नहीं होता और बाद में नुकसान होता है!"),
            make_seg(10, 122.0, 136.0, "तीसरा किस्सा सुनो जब अचानक सब बदल गया।"),
            make_seg(11, 136.0, 150.0, "इसलिए हमेशा ध्यान रखो कि ये नियम बहुत जरूरी है।"),
        ];

        // Zero audio peaks: script analysis alone should still find multiple quality clips
        let initial = generate_clip_candidates(&segments, &[], 155.0);
        assert!(initial.len() >= 2, "Expected >= 2 script-driven clips, got {}", initial.len());
        for c in &initial {
            assert!(!c.title.is_empty());
            assert!(!c.hook_tags.is_empty());
            assert!(c.hook_tags.iter().all(|t| !t.contains('%') && !t.contains("wps")));
        }

        // Finding more clips should discover additional moments or gaps without duplicating existing IDs
        let more = find_more_clip_candidates(&segments, &[], 155.0, &initial);
        let initial_ids: HashSet<&str> = initial.iter().map(|c| c.id.as_str()).collect();
        for c in &more {
            assert!(!initial_ids.contains(c.id.as_str()));
        }
    }

    #[test]
    fn test_hindi_dominant_stream_filters_pure_english_game_cutscenes() {
        let segments = vec![
            // Pure English game cutscene (0..38s) - zero Hindi/Hinglish or streamer cues
            make_seg(1, 0.0, 12.0, "Commander, the reactor core is destabilizing in sector seven!"),
            make_seg(2, 12.0, 24.0, "Evacuate all personnel before the containment field collapses completely."),
            make_seg(3, 24.0, 36.0, "Negative soldier, our mission parameters require holding this perimeter."),
            // Hindi/Hinglish streamer commentary (42..78s)
            make_seg(4, 42.0, 54.0, "Arre bhai dekho kya crazy scene ho gaya yahan pe!"),
            make_seg(5, 54.0, 66.0, "Matlab yaar sach mein mujhe laga nahi tha itna khatarnak twist hoga."),
            make_seg(6, 66.0, 78.0, "Chat batao kaisa laga ye clutch, maza aa gaya na bhaiyo!"),
        ];

        let clips = generate_clip_candidates(&segments, &[], 82.0);
        assert!(!clips.is_empty(), "Expected Hindi/Hinglish streamer clip");
        for clip in &clips {
            assert!(
                clip.start_sec >= 40.0,
                "Expected pure-English cutscene clip to be filtered out, got clip at {}s: {}",
                clip.start_sec,
                clip.title
            );
        }
    }

    #[test]
    fn test_clips_sorted_chronologically_start_to_end() {
        let segments = vec![
            make_seg(1, 10.0, 22.0, "So here is a nice point about how things work."),
            make_seg(2, 22.0, 34.0, "And then we see the basic difference in the rule."),
            make_seg(3, 60.0, 72.0, "Wait bro kya insane crazy clutch! Unbelievable twist!"),
            make_seg(4, 72.0, 86.0, "Look at what happened next, honestly nobody expected that!"),
            make_seg(5, 86.0, 98.0, "Because that mistake turned into the most hilarious moment!"),
        ];

        let clips = generate_clip_candidates(&segments, &[], 105.0);
        assert!(!clips.is_empty());
        for w in clips.windows(2) {
            assert!(
                w[0].start_sec <= w[1].start_sec,
                "Expected clips sorted chronologically, got {} then {}",
                w[0].start_sec,
                w[1].start_sec
            );
        }
    }

    #[test]
    fn test_flat_game_cutscene_without_streamer_moments_returns_zero_clips() {
        let segments = vec![
            make_seg(1, 0.0, 12.0, "Commander, proceed to the northern corridor for extraction."),
            make_seg(2, 12.0, 24.0, "The perimeter sensors indicate minimal patrol activity in sector four."),
            make_seg(3, 24.0, 36.0, "Follow the waypoint coordinates to reach the containment chamber."),
            make_seg(4, 36.0, 48.0, "Mission protocol requires maintaining radio silence until objective completion."),
        ];

        let clips = generate_clip_candidates(&segments, &[], 55.0);
        assert!(
            clips.is_empty(),
            "Expected zero clips for flat game cutscene with no streamer moments, got {}",
            clips.len()
        );
    }

    #[test]
    fn test_english_stream_filters_npc_cutscene_even_with_loud_game_sfx() {
        let segments = vec![
            // Dramatic English NPC cutscene (0..36s) + loud stereo explosion peak
            make_seg(1, 0.0, 12.0, "You dare challenge the prophecy of this ancient realm!"),
            make_seg(2, 12.0, 24.0, "The containment field is failing, evacuate sector four immediately!"),
            make_seg(3, 24.0, 36.0, "Our people shall never surrender to the invaders!"),
            // English streamer live reaction (40..76s) + dry center-mic peak
            make_seg(4, 40.0, 52.0, "Bro what?! No way that actually hit me behind me!"),
            make_seg(5, 52.0, 64.0, "Chat clip that right now, I was literally one HP and still clutched!"),
            make_seg(6, 64.0, 76.0, "Let's go guys, that lobby was insane!"),
        ];
        let peaks = vec![
            AudioPeak {
                timestamp_sec: 16.0,
                timestamp_formatted: "00:00:16".to_string(),
                intensity: 0.92,
                peak_type: "High Energy Outburst / Scream".to_string(),
                streamer_confidence: Some(0.22),
            },
            AudioPeak {
                timestamp_sec: 46.0,
                timestamp_formatted: "00:00:46".to_string(),
                intensity: 0.88,
                peak_type: "Streamer Outburst / Reaction".to_string(),
                streamer_confidence: Some(0.91),
            },
        ];

        let clips = generate_clip_candidates(&segments, &peaks, 80.0);
        assert!(!clips.is_empty(), "Expected English streamer moment clip");
        for clip in &clips {
            assert!(
                clip.start_sec >= 38.0,
                "Expected English NPC cutscene at {}s to be filtered out: {}",
                clip.start_sec,
                clip.title
            );
        }
        assert!(clips.iter().any(|c| c.hook_tags.iter().any(|t| t == "Streamer Moment")));
    }

    #[test]
    fn test_romanized_hinglish_transcript_detects_streamer_and_filters_cutscene() {
        let segments = vec![
            make_seg(1, 0.0, 12.0, "Mission parameters require holding the northern corridor."),
            make_seg(2, 12.0, 24.0, "Hostiles detected near the reactor core, stand by for extraction."),
            make_seg(3, 24.0, 36.0, "Copy that commander, proceeding to checkpoint bravo now."),
            make_seg(4, 40.0, 52.0, "Arre bhai dekho ye kya crazy scene ho gaya yahan pe!"),
            make_seg(5, 52.0, 64.0, "Mujhe laga nahin tha ki itna zabardast clutch nikal jayega."),
            make_seg(6, 64.0, 76.0, "Bahut maza aaya yaar, chat batao kaisa laga ye game!"),
        ];

        let clips = generate_clip_candidates(&segments, &[], 80.0);
        assert!(!clips.is_empty(), "Expected Romanized Hinglish streamer clip");
        for clip in &clips {
            assert!(clip.start_sec >= 38.0);
        }
    }

    #[test]
    fn test_speaker_brain_excludes_non_streamer_segments_and_titles_from_streamer_line() {
        let mut npc1 = make_seg(1, 0.0, 12.0, "Wait! What happened to the reactor core in sector seven?!");
        npc1.is_streamer = Some(false);
        npc1.streamer_score = Some(0.14);

        let mut npc2 = make_seg(2, 12.0, 24.0, "Look! Why did the commander evacuate the citadel?!");
        npc2.is_streamer = Some(false);
        npc2.streamer_score = Some(0.18);

        let mut s1 = make_seg(3, 30.0, 42.0, "Okay guys check out this lobby right now.");
        s1.is_streamer = Some(true);
        s1.streamer_score = Some(0.76);

        let mut s2 = make_seg(4, 42.0, 54.0, "Wait bro why did that clutch actually work?!");
        s2.is_streamer = Some(true);
        s2.streamer_score = Some(0.95);

        let mut s3 = make_seg(5, 54.0, 66.0, "Chat clip that insanity immediately!");
        s3.is_streamer = Some(true);
        s3.streamer_score = Some(0.88);

        let clips = generate_clip_candidates(&[npc1, npc2, s1, s2, s3], &[], 70.0);
        assert!(!clips.is_empty());
        for clip in &clips {
            assert!(clip.start_sec >= 29.0, "NPC segment leaked into clip: {}", clip.title);
            assert!(
                clip.title.contains("Wait bro why did that clutch"),
                "Expected title from strongest streamer line, got: {}",
                clip.title
            );
        }
    }

    #[test]
    fn test_devanagari_title_transliterates_to_hinglish_preserving_english_words() {
        let converted = devanagari_to_roman_hinglish("अरे भाई देखो what a crazy clutch है ये!");
        assert!(!converted.chars().any(is_devanagari_char));
        assert!(converted.contains("bhai"));
        assert!(converted.contains("dekho"));
        assert!(converted.contains("what a crazy clutch"));
    }

    #[test]
    fn test_find_more_rejects_low_value_filler_segments() {
        let segments = vec![
            make_seg(1, 0.0, 12.0, "Wait bro kya crazy mistake most people make every single day?"),
            make_seg(2, 12.0, 24.0, "Look at the actual reason why that strategy fails in real life!"),
            make_seg(3, 24.0, 36.0, "Let me explain the exact rule that fixes it."),
            // Low-value filler in remaining gap (no hooks, insights, arc, or audio peaks)
            make_seg(4, 45.0, 58.0, "Walking down the hallway checking inventory items on the left side."),
            make_seg(5, 58.0, 71.0, "Opening the wooden door and going to the next room slowly."),
            make_seg(6, 71.0, 84.0, "Picking up three bandages and reloading the rifle magazine."),
        ];

        let initial = generate_clip_candidates(&segments, &[], 90.0);
        assert_eq!(initial.len(), 1);
        let more = find_more_clip_candidates(&segments, &[], 90.0, &initial);
        assert!(
            more.is_empty(),
            "Expected zero filler clips from find_more_clip_candidates, got {}",
            more.len()
        );
    }

    #[test]
    fn test_convert_segments_to_hinglish_preserves_timestamps() {
        let mut s = make_seg(1, 12.5, 18.0, "अरे भाई GPU check करो!");
        s.words = vec![
            Word { word: " अरे".to_string(), start: 12.5, end: 13.0, start_formatted: None, end_formatted: None, probability: Some(0.9) },
            Word { word: " भाई".to_string(), start: 13.0, end: 13.6, start_formatted: None, end_formatted: None, probability: Some(0.9) },
            Word { word: " GPU".to_string(), start: 13.6, end: 14.2, start_formatted: None, end_formatted: None, probability: Some(0.9) },
            Word { word: " check".to_string(), start: 14.2, end: 15.0, start_formatted: None, end_formatted: None, probability: Some(0.9) },
            Word { word: " करो!".to_string(), start: 15.0, end: 16.0, start_formatted: None, end_formatted: None, probability: Some(0.9) },
        ];
        let out = convert_segments_to_hinglish(&[s.clone()]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].start, s.start);
        assert_eq!(out[0].end, s.end);
        assert_eq!(out[0].words.len(), s.words.len());
        for (orig, conv) in s.words.iter().zip(out[0].words.iter()) {
            assert_eq!(orig.start, conv.start);
            assert_eq!(orig.end, conv.end);
            assert!(!conv.word.chars().any(is_devanagari_char));
        }
        assert!(out[0].text.contains("GPU check"));
    }
}
