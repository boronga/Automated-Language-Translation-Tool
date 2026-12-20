use serde::{Deserialize, Serialize};

pub const MAX_INPUT_CHARS: usize = 8000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptRequest {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub tone: String,
    pub direct_translate: bool,
}

pub fn tone_instruction(tone: &str) -> &'static str {
    match tone.to_lowercase().as_str() {
        "professional" => "Polite, clear, workplace-appropriate tone (emails, Slack, docs).",
        "concise" => "Short, direct, and stripped of filler while keeping key meaning.",
        "technical" => "Preserve code identifiers, API names, commands, and engineering terminology accurately.",
        _ => "Idiomatic, clear, natural everyday communication.",
    }
}

pub fn build_messages(req: &PromptRequest) -> Vec<(String, String)> {
    let tone_desc = tone_instruction(&req.tone);
    let system = if req.direct_translate {
        format!(
            "You are a concise {src}-to-{tgt} translator.\n\
             Translate the user's text inside <input>...</input> into {tgt}.\n\
             Style: {tone_desc}\n\
             Output ONLY the following XML-like section with no preamble, no explanations, and no markdown code fences:\n\
             <translation>\n...\n</translation>\n\
             Preserve inline code, quotes, and line breaks.",
            src = req.source_lang,
            tgt = req.target_lang,
            tone_desc = tone_desc,
        )
    } else {
        format!(
            "You are a concise {src}-to-{tgt} writing polisher and translator.\n\
             First polish the user's text inside <input>...</input> into clearer, natural {src}, \
             then translate the polished text into {tgt}.\n\
             Style: {tone_desc}\n\
             Output ONLY the following two XML-like sections with no preamble, no explanations, and no markdown code fences:\n\
             <polished>\n...\n</polished>\n\
             <translation>\n...\n</translation>\n\
             Preserve inline code, quotes, and line breaks.",
            src = req.source_lang,
            tgt = req.target_lang,
            tone_desc = tone_desc,
        )
    };

    let user = format!("<input>\n{}\n</input>", req.text);
    vec![("system".to_string(), system), ("user".to_string(), user)]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParseState {
    Outside,
    InPolished,
    InTranslation,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamDelta {
    pub polished_delta: String,
    pub translation_delta: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FinalizedOutput {
    pub polished: String,
    pub translation: String,
    pub fallback_unparsed: bool,
}

pub struct StreamTagParser {
    state: ParseState,
    pending: String,
    raw_all: String,
    polished: String,
    translation: String,
    saw_polished_tag: bool,
    saw_translation_tag: bool,
}

impl StreamTagParser {
    pub fn new() -> Self {
        Self {
            state: ParseState::Outside,
            pending: String::new(),
            raw_all: String::new(),
            polished: String::new(),
            translation: String::new(),
            saw_polished_tag: false,
            saw_translation_tag: false,
        }
    }

    pub fn push(&mut self, chunk: &str) -> StreamDelta {
        self.raw_all.push_str(chunk);
        self.pending.push_str(chunk);

        let mut delta = StreamDelta::default();
        let tags: &[(&str, Option<ParseState>)] = &[
            ("<polished>", Some(ParseState::InPolished)),
            ("</polished>", Some(ParseState::Outside)),
            ("<translation>", Some(ParseState::InTranslation)),
            ("</translation>", Some(ParseState::Outside)),
        ];

        loop {
            // Find earliest complete known tag in self.pending
            let mut earliest: Option<(usize, &str, ParseState)> = None;
            for (tag, next_state) in tags {
                if let Some(pos) = self.pending.find(tag) {
                    let ns = next_state.unwrap();
                    if earliest.map_or(true, |(ep, _, _)| pos < ep) {
                        earliest = Some((pos, *tag, ns));
                    }
                }
            }

            if let Some((pos, tag, next_state)) = earliest {
                let before = self.pending[..pos].to_string();
                self.emit_text(&before, &mut delta);
                let after_idx = pos + tag.len();
                self.pending.drain(..after_idx);
                if tag == "<polished>" {
                    self.saw_polished_tag = true;
                } else if tag == "<translation>" {
                    self.saw_translation_tag = true;
                }
                self.state = next_state;
                continue;
            }

            // No complete tag found; keep any trailing partial tag prefix (starting at last '<')
            if let Some(lt_pos) = self.pending.rfind('<') {
                let suffix = &self.pending[lt_pos..];
                let could_be_tag = tags.iter().any(|(tag, _)| tag.starts_with(suffix));
                if could_be_tag {
                    if lt_pos > 0 {
                        let safe = self.pending[..lt_pos].to_string();
                        self.emit_text(&safe, &mut delta);
                        self.pending.drain(..lt_pos);
                    }
                    break;
                }
            }

            // Safe to flush everything in pending
            if !self.pending.is_empty() {
                let safe = std::mem::take(&mut self.pending);
                self.emit_text(&safe, &mut delta);
            }
            break;
        }

        delta
    }

    fn emit_text(&mut self, text: &str, delta: &mut StreamDelta) {
        if text.is_empty() {
            return;
        }
        match self.state {
            ParseState::Outside => {}
            ParseState::InPolished => {
                let cleaned = if self.polished.is_empty() {
                    text.trim_start_matches(['\r', '\n'])
                } else {
                    text
                };
                self.polished.push_str(cleaned);
                delta.polished_delta.push_str(cleaned);
            }
            ParseState::InTranslation => {
                let cleaned = if self.translation.is_empty() {
                    text.trim_start_matches(['\r', '\n'])
                } else {
                    text
                };
                self.translation.push_str(cleaned);
                delta.translation_delta.push_str(cleaned);
            }
        }
    }

    pub fn finish(mut self) -> FinalizedOutput {
        if !self.pending.is_empty() {
            let tail = std::mem::take(&mut self.pending);
            let mut dummy = StreamDelta::default();
            self.emit_text(&tail, &mut dummy);
        }

        if self.saw_translation_tag || self.saw_polished_tag {
            let polished = strip_outer_markdown_fence(self.polished.trim());
            let translation = strip_outer_markdown_fence(self.translation.trim());
            if !translation.is_empty() || !polished.is_empty() {
                return FinalizedOutput {
                    polished,
                    translation,
                    fallback_unparsed: !self.saw_translation_tag,
                };
            }
        }

        // Graceful fallback: strip accidental markdown fences and place raw output in translation
        let cleaned_raw = strip_outer_markdown_fence(self.raw_all.trim());
        FinalizedOutput {
            polished: String::new(),
            translation: cleaned_raw,
            fallback_unparsed: true,
        }
    }
}

pub fn strip_outer_markdown_fence(input: &str) -> String {
    let trimmed = input.trim();
    if !trimmed.starts_with("```") {
        return trimmed.to_string();
    }
    let mut lines = trimmed.lines();
    let first = lines.next().unwrap_or("");
    if !first.trim_start().starts_with("```") {
        return trimmed.to_string();
    }
    let rest: Vec<&str> = lines.collect();
    if let Some(last) = rest.last() {
        if last.trim() == "```" {
            return rest[..rest.len() - 1].join("\n").trim().to_string();
        }
    }
    trimmed.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_split_tags_char_by_char() {
        let full = "<polished>\n你好，“世界”\n用 `Ctrl+Enter`\n</polished>\n<translation>\nHello, \"world\"\nUse `Ctrl+Enter`\n</translation>";
        let mut parser = StreamTagParser::new();
        let mut p_stream = String::new();
        let mut t_stream = String::new();
        for ch in full.chars() {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            let d = parser.push(s);
            p_stream.push_str(&d.polished_delta);
            t_stream.push_str(&d.translation_delta);
        }
        let out = parser.finish();
        assert!(!out.fallback_unparsed);
        assert_eq!(out.polished, "你好，“世界”\n用 `Ctrl+Enter`");
        assert_eq!(out.translation, "Hello, \"world\"\nUse `Ctrl+Enter`");
        assert_eq!(p_stream.trim(), out.polished);
        assert_eq!(t_stream.trim(), out.translation);
    }

    #[test]
    fn strips_markdown_fences_and_falls_back_when_tags_missing() {
        let raw = "```text\nHello world from fallback.\n```";
        let mut parser = StreamTagParser::new();
        parser.push(raw);
        let out = parser.finish();
        assert!(out.fallback_unparsed);
        assert_eq!(out.polished, "");
        assert_eq!(out.translation, "Hello world from fallback.");
    }

    #[test]
    fn handles_fenced_xml_with_tags_inside() {
        let raw = "```xml\n<polished>\n中文润色\n</polished>\n<translation>\nEnglish output\n</translation>\n```";
        let mut parser = StreamTagParser::new();
        parser.push(raw);
        let out = parser.finish();
        assert!(!out.fallback_unparsed);
        assert_eq!(out.polished, "中文润色");
        assert_eq!(out.translation, "English output");
    }
}
