// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! HTML tokenizer: a `&str` -> [`Token`] stream, with no DOM awareness
//! (`../development/browser_core/research/html-parsing.md` §1/§2: in both
//! Gecko and Blink the tokenizer talks to the tree builder only through a
//! narrow callback/token interface, never touching the tree itself).
//!
//! Scope, per `phase-2-mvp-scope/PLAN.md`'s "MVP HTML scope": the tag and
//! attribute state machine is implemented close to the full spec (this is
//! the part `html-parsing.md` found "not optional" -- it's what correctly
//! delimits tokens in well-formed documents at all, not error recovery).
//! Comments and doctypes are scanned for their terminator (`-->` / `>`)
//! rather than modeled as their own sub-state-machines, since neither
//! engine's tree builder needs their *content*, only the fact that one
//! occurred (Initial-mode's doctype check) -- BlueIce doesn't materialize
//! either as a DOM node (see `tree_builder.rs`). RAWTEXT/RCDATA content
//! (`<script>`/`<style>`/`<textarea>`/`<title>`) is consumed via a direct
//! lookahead for the matching end tag rather than simulating the spec's
//! per-character `RAWTEXTLessThanSign`/`RAWTEXTEndTagOpen`/`RAWTEXTEndTagName`
//! sub-states -- behaviorally equivalent for well-formed real pages, which
//! is all the MVP bar requires. Foreign-content states (CDATA sections)
//! are not implemented at all, per the foreign-content cut.

/// Which state family the tokenizer's `Data`-equivalent state consumes
/// text under. The tree builder pushes this back into the tokenizer right
/// after inserting a `<script>`/`<style>`/`<textarea>`/`<title>` element
/// -- mirroring how Gecko/Blink let the tree builder switch tokenizer
/// state for exactly these elements (`html-parsing.md` §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentModel {
    Data,
    Rcdata,
    Rawtext,
    /// `<script>` content specifically -- unlike plain [`ContentModel::Rawtext`]
    /// (used by `<style>`), script content has its own "script data
    /// escaped"/"script data double escaped" sub-states triggered by a
    /// literal `<!--` inside the content (real pages rely on this to
    /// hide inline script from pre-`<script>`-aware browsers); see
    /// [`Tokenizer::consume_script_data`].
    ScriptData,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Token {
    /// A `<!DOCTYPE ...>` occurred. Content is discarded -- BlueIce's MVP
    /// doesn't implement quirks-mode-specific behavior (see tree_builder).
    Doctype,
    /// A comment occurred. Content is discarded -- comments aren't
    /// materialized as DOM nodes for MVP (they don't affect rendering).
    Comment,
    StartTag {
        name: String,
        attrs: Vec<(String, String)>,
        self_closing: bool,
    },
    EndTag {
        name: String,
    },
    /// A run of consecutive character data (character references already
    /// resolved), coalesced rather than emitted one code point at a time.
    Character(String),
    Eof,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Data,
    TagOpen,
    EndTagOpen,
    TagName,
    BeforeAttributeName,
    AttributeName,
    AfterAttributeName,
    BeforeAttributeValue,
    AttributeValueDoubleQuoted,
    AttributeValueSingleQuoted,
    AttributeValueUnquoted,
    AfterAttributeValueQuoted,
    SelfClosingStartTag,
}

fn is_html_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0C' | '\r')
}

/// The WHATWG "numeric character reference end state" code-point
/// resolution: null, surrogates, and out-of-range values become
/// U+FFFD; the legacy Windows-1252 C1-control range (0x80-0x9F)
/// remaps to the specific Unicode punctuation/symbol characters real
/// browsers still emit there for historical compatibility (a fixed,
/// spec-mandated table, not a guess) rather than the raw control
/// character `char::from_u32` alone would produce. Found incomplete by
/// `tests/wpt_corpus.rs` against the WPT corpus (`entities01.dat`):
/// `&#x80;` must resolve to U+20AC "€", and `&#x0000;` must resolve to
/// U+FFFD, neither of which a plain `char::from_u32(code)` gives.
fn resolve_numeric_character_reference(code: u32) -> char {
    if code == 0 || code > 0x10FFFF || (0xD800..=0xDFFF).contains(&code) {
        return '\u{FFFD}';
    }
    let remapped = match code {
        0x80 => Some(0x20AC),
        0x82 => Some(0x201A),
        0x83 => Some(0x0192),
        0x84 => Some(0x201E),
        0x85 => Some(0x2026),
        0x86 => Some(0x2020),
        0x87 => Some(0x2021),
        0x88 => Some(0x02C6),
        0x89 => Some(0x2030),
        0x8A => Some(0x0160),
        0x8B => Some(0x2039),
        0x8C => Some(0x0152),
        0x8E => Some(0x017D),
        0x91 => Some(0x2018),
        0x92 => Some(0x2019),
        0x93 => Some(0x201C),
        0x94 => Some(0x201D),
        0x95 => Some(0x2022),
        0x96 => Some(0x2013),
        0x97 => Some(0x2014),
        0x98 => Some(0x02DC),
        0x99 => Some(0x2122),
        0x9A => Some(0x0161),
        0x9B => Some(0x203A),
        0x9C => Some(0x0153),
        0x9E => Some(0x017E),
        0x9F => Some(0x0178),
        _ => None,
    };
    char::from_u32(remapped.unwrap_or(code)).unwrap_or('\u{FFFD}')
}

pub struct Tokenizer {
    input: Vec<char>,
    pos: usize,
    state: State,
    content_model: ContentModel,
    /// The tag name of the most recently emitted start tag -- an "end tag
    /// token is appropriate" (spec term) if its name matches this one.
    last_start_tag_name: Option<String>,
    last_comment: String,

    tag_name: String,
    tag_is_end: bool,
    tag_self_closing: bool,
    tag_attrs: Vec<(String, String)>,
    attr_name: String,
    attr_value: String,

    text_buffer: String,
}

impl Tokenizer {
    pub fn new(input: &str) -> Self {
        // Spec's input-stream preprocessing step, done once up front:
        // every CRLF pair, and any remaining lone CR, is normalized to a
        // single LF before tokenization ever sees it -- otherwise a `\r`
        // wouldn't match the "leading LF right after `<pre>`" stripping
        // rule (`TreeBuilder::consume_leading_newline_strip`), and a
        // `\r\n` would show up as two line breaks instead of one.
        let normalized = input.replace("\r\n", "\n").replace('\r', "\n");
        Tokenizer {
            input: normalized.chars().collect(),
            pos: 0,
            state: State::Data,
            content_model: ContentModel::Data,
            last_start_tag_name: None,
            last_comment: String::new(),
            tag_name: String::new(),
            tag_is_end: false,
            tag_self_closing: false,
            tag_attrs: Vec::new(),
            attr_name: String::new(),
            attr_value: String::new(),
            text_buffer: String::new(),
        }
    }

    /// Switches the tokenizer's content model. Always returns to plain
    /// `Data`-state scanning position (the caller only ever calls this
    /// right after receiving a `StartTag` token, at which point the
    /// tokenizer's internal state is already back at `State::Data`).
    pub fn set_content_model(&mut self, model: ContentModel) {
        self.content_model = model;
        self.state = State::Data;
    }

    fn peek(&self) -> Option<char> {
        self.input.get(self.pos).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let c = self.peek();
        if c.is_some() {
            self.pos += 1;
        }
        c
    }

    fn matches_ahead(&self, s: &str) -> bool {
        s.chars()
            .enumerate()
            .all(|(i, c)| self.input.get(self.pos + i) == Some(&c))
    }

    fn matches_ahead_ignore_case(&self, s: &str) -> bool {
        s.chars().enumerate().all(|(i, c)| {
            self.input
                .get(self.pos + i)
                .is_some_and(|&input_c| input_c.eq_ignore_ascii_case(&c))
        })
    }

    pub fn next_token(&mut self) -> Token {
        loop {
            match self.state {
                State::Data => match self.content_model {
                    ContentModel::Rcdata => return self.consume_rawtext_or_rcdata(true),
                    ContentModel::Rawtext => return self.consume_rawtext_or_rcdata(false),
                    ContentModel::ScriptData => return self.consume_script_data(),
                    ContentModel::Data => match self.peek() {
                        None => return self.flush_text_or_eof(),
                        Some('<') => {
                            if !self.text_buffer.is_empty() {
                                return self.flush_text_or_eof();
                            }
                            self.advance();
                            self.state = State::TagOpen;
                        }
                        Some('&') => {
                            self.advance();
                            let s = self.consume_character_reference(false);
                            self.text_buffer.push_str(&s);
                        }
                        Some(c) => {
                            self.advance();
                            // Unlike RAWTEXT/RCDATA/script-data below, the
                            // ordinary "data state" emits a literal
                            // U+0000 character token as-is (no U+FFFD
                            // substitution here) -- tree construction is
                            // what's responsible for ignoring it in the
                            // insertion modes that care (see
                            // `TreeBuilder::strip_null_characters`).
                            self.text_buffer.push(c);
                        }
                    },
                },

                State::TagOpen => match self.peek() {
                    Some(c) if c.is_ascii_alphabetic() => {
                        self.tag_is_end = false;
                        self.tag_name.clear();
                        self.tag_attrs.clear();
                        self.tag_self_closing = false;
                        self.state = State::TagName;
                    }
                    Some('/') => {
                        self.advance();
                        self.state = State::EndTagOpen;
                    }
                    Some('!') => {
                        self.advance();
                        if self.matches_ahead("--") {
                            self.pos += 2;
                            return self.consume_comment();
                        } else if self.matches_ahead_ignore_case("DOCTYPE") {
                            self.pos += 7;
                            return self.consume_doctype();
                        } else {
                            return self.consume_bogus_comment();
                        }
                    }
                    Some('?') => return self.consume_bogus_comment(),
                    None => {
                        self.state = State::Data;
                        return Token::Character("<".to_string());
                    }
                    _ => {
                        self.state = State::Data;
                        self.text_buffer.push('<');
                    }
                },

                State::EndTagOpen => match self.peek() {
                    Some(c) if c.is_ascii_alphabetic() => {
                        self.tag_is_end = true;
                        self.tag_name.clear();
                        self.tag_attrs.clear();
                        self.tag_self_closing = false;
                        self.state = State::TagName;
                    }
                    Some('>') => {
                        self.advance();
                        self.state = State::Data;
                    }
                    None => {
                        self.state = State::Data;
                        return Token::Character("</".to_string());
                    }
                    _ => return self.consume_bogus_comment(),
                },

                State::TagName => match self.peek() {
                    Some(c) if is_html_space(c) => {
                        self.advance();
                        self.state = State::BeforeAttributeName;
                    }
                    Some('/') => {
                        self.advance();
                        self.state = State::SelfClosingStartTag;
                    }
                    Some('>') => {
                        self.advance();
                        return self.emit_tag();
                    }
                    // Spec: EOF while tokenizing a tag (any of these
                    // states) is an "eof-in-tag" parse error whose
                    // action is to *discard* the in-progress tag and
                    // reconsume the EOF in the data state -- not emit
                    // whatever partial tag had been accumulated so far.
                    // Confirmed against the reference `Tokenizer.java`
                    // (its `eofloop`'s `TAG_NAME`/attribute-state cases
                    // call an err-reporting fn and `break eofloop`,
                    // never an `emitStartTag`/`emitEndTag` matching
                    // function, unlike e.g. its `BOGUS_COMMENT` case).
                    // Found by the WPT corpus's `webkit02.dat#4`: `<img
                    // src="" border="0" alt="` truncated by EOF inside
                    // the still-open `alt` attribute value must produce
                    // an empty `<body>`, not an `<img>` with the rest of
                    // the document swallowed into `alt`'s value.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                    Some(c) => {
                        self.advance();
                        self.tag_name.push(c.to_ascii_lowercase());
                    }
                },

                State::BeforeAttributeName => match self.peek() {
                    Some(c) if is_html_space(c) => {
                        self.advance();
                    }
                    Some('/') => {
                        self.advance();
                        self.state = State::SelfClosingStartTag;
                    }
                    Some('>') => {
                        self.advance();
                        return self.emit_tag();
                    }
                    // Spec: EOF while tokenizing a tag (any of these
                    // states) is an "eof-in-tag" parse error whose
                    // action is to *discard* the in-progress tag and
                    // reconsume the EOF in the data state -- not emit
                    // whatever partial tag had been accumulated so far.
                    // Confirmed against the reference `Tokenizer.java`
                    // (its `eofloop`'s `TAG_NAME`/attribute-state cases
                    // call an err-reporting fn and `break eofloop`,
                    // never an `emitStartTag`/`emitEndTag` matching
                    // function, unlike e.g. its `BOGUS_COMMENT` case).
                    // Found by the WPT corpus's `webkit02.dat#4`: `<img
                    // src="" border="0" alt="` truncated by EOF inside
                    // the still-open `alt` attribute value must produce
                    // an empty `<body>`, not an `<img>` with the rest of
                    // the document swallowed into `alt`'s value.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                    _ => {
                        self.attr_name.clear();
                        self.attr_value.clear();
                        self.state = State::AttributeName;
                    }
                },

                State::AttributeName => match self.peek() {
                    Some(c) if is_html_space(c) => {
                        self.advance();
                        self.state = State::AfterAttributeName;
                    }
                    Some('/') => {
                        self.commit_pending_attr();
                        self.advance();
                        self.state = State::SelfClosingStartTag;
                    }
                    Some('=') => {
                        self.advance();
                        self.state = State::BeforeAttributeValue;
                    }
                    Some('>') => {
                        self.commit_pending_attr();
                        self.advance();
                        return self.emit_tag();
                    }
                    // See the sibling `TagName`/`SelfClosingStartTag`
                    // EOF arms' shared doc comment above for why this
                    // discards the tag (including this attribute) and
                    // reconsumes EOF in the data state, rather than
                    // emitting the tag via `self.emit_tag()`.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                    Some(c) => {
                        self.advance();
                        self.attr_name.push(c.to_ascii_lowercase());
                    }
                },

                State::AfterAttributeName => match self.peek() {
                    Some(c) if is_html_space(c) => {
                        self.advance();
                    }
                    Some('/') => {
                        self.commit_pending_attr();
                        self.advance();
                        self.state = State::SelfClosingStartTag;
                    }
                    Some('=') => {
                        self.advance();
                        self.state = State::BeforeAttributeValue;
                    }
                    Some('>') => {
                        self.commit_pending_attr();
                        self.advance();
                        return self.emit_tag();
                    }
                    // See the sibling `TagName`/`SelfClosingStartTag`
                    // EOF arms' shared doc comment above for why this
                    // discards the tag (including this attribute) and
                    // reconsumes EOF in the data state, rather than
                    // emitting the tag via `self.emit_tag()`.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                    _ => {
                        self.commit_pending_attr();
                        self.attr_name.clear();
                        self.state = State::AttributeName;
                    }
                },

                State::BeforeAttributeValue => match self.peek() {
                    Some(c) if is_html_space(c) => {
                        self.advance();
                    }
                    Some('"') => {
                        self.advance();
                        self.state = State::AttributeValueDoubleQuoted;
                    }
                    Some('\'') => {
                        self.advance();
                        self.state = State::AttributeValueSingleQuoted;
                    }
                    Some('>') => {
                        self.commit_pending_attr();
                        self.advance();
                        return self.emit_tag();
                    }
                    // See the sibling `TagName`/`SelfClosingStartTag`
                    // EOF arms' shared doc comment above for why this
                    // discards the tag (including this attribute) and
                    // reconsumes EOF in the data state, rather than
                    // emitting the tag via `self.emit_tag()`.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                    _ => {
                        self.state = State::AttributeValueUnquoted;
                    }
                },

                State::AttributeValueDoubleQuoted => match self.peek() {
                    Some('"') => {
                        self.commit_pending_attr();
                        self.advance();
                        self.state = State::AfterAttributeValueQuoted;
                    }
                    Some('&') => {
                        self.advance();
                        let s = self.consume_character_reference(true);
                        self.attr_value.push_str(&s);
                    }
                    Some(c) => {
                        self.advance();
                        self.attr_value.push(c);
                    }
                    // See the sibling `TagName`/`SelfClosingStartTag`
                    // EOF arms' shared doc comment above for why this
                    // discards the tag (including this attribute) and
                    // reconsumes EOF in the data state, rather than
                    // emitting the tag via `self.emit_tag()`.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                },

                State::AttributeValueSingleQuoted => match self.peek() {
                    Some('\'') => {
                        self.commit_pending_attr();
                        self.advance();
                        self.state = State::AfterAttributeValueQuoted;
                    }
                    Some('&') => {
                        self.advance();
                        let s = self.consume_character_reference(true);
                        self.attr_value.push_str(&s);
                    }
                    Some(c) => {
                        self.advance();
                        self.attr_value.push(c);
                    }
                    // See the sibling `TagName`/`SelfClosingStartTag`
                    // EOF arms' shared doc comment above for why this
                    // discards the tag (including this attribute) and
                    // reconsumes EOF in the data state, rather than
                    // emitting the tag via `self.emit_tag()`.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                },

                State::AttributeValueUnquoted => match self.peek() {
                    Some(c) if is_html_space(c) => {
                        self.commit_pending_attr();
                        self.advance();
                        self.state = State::BeforeAttributeName;
                    }
                    Some('&') => {
                        self.advance();
                        let s = self.consume_character_reference(true);
                        self.attr_value.push_str(&s);
                    }
                    Some('>') => {
                        self.commit_pending_attr();
                        self.advance();
                        return self.emit_tag();
                    }
                    Some(c) => {
                        self.advance();
                        self.attr_value.push(c);
                    }
                    // See the sibling `TagName`/`SelfClosingStartTag`
                    // EOF arms' shared doc comment above for why this
                    // discards the tag (including this attribute) and
                    // reconsumes EOF in the data state, rather than
                    // emitting the tag via `self.emit_tag()`.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                },

                State::AfterAttributeValueQuoted => match self.peek() {
                    Some(c) if is_html_space(c) => {
                        self.advance();
                        self.state = State::BeforeAttributeName;
                    }
                    Some('/') => {
                        self.advance();
                        self.state = State::SelfClosingStartTag;
                    }
                    Some('>') => {
                        self.advance();
                        return self.emit_tag();
                    }
                    // Spec: EOF while tokenizing a tag (any of these
                    // states) is an "eof-in-tag" parse error whose
                    // action is to *discard* the in-progress tag and
                    // reconsume the EOF in the data state -- not emit
                    // whatever partial tag had been accumulated so far.
                    // Confirmed against the reference `Tokenizer.java`
                    // (its `eofloop`'s `TAG_NAME`/attribute-state cases
                    // call an err-reporting fn and `break eofloop`,
                    // never an `emitStartTag`/`emitEndTag` matching
                    // function, unlike e.g. its `BOGUS_COMMENT` case).
                    // Found by the WPT corpus's `webkit02.dat#4`: `<img
                    // src="" border="0" alt="` truncated by EOF inside
                    // the still-open `alt` attribute value must produce
                    // an empty `<body>`, not an `<img>` with the rest of
                    // the document swallowed into `alt`'s value.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                    _ => {
                        self.state = State::BeforeAttributeName;
                    }
                },

                State::SelfClosingStartTag => match self.peek() {
                    Some('>') => {
                        self.tag_self_closing = true;
                        self.advance();
                        return self.emit_tag();
                    }
                    // Spec: EOF while tokenizing a tag (any of these
                    // states) is an "eof-in-tag" parse error whose
                    // action is to *discard* the in-progress tag and
                    // reconsume the EOF in the data state -- not emit
                    // whatever partial tag had been accumulated so far.
                    // Confirmed against the reference `Tokenizer.java`
                    // (its `eofloop`'s `TAG_NAME`/attribute-state cases
                    // call an err-reporting fn and `break eofloop`,
                    // never an `emitStartTag`/`emitEndTag` matching
                    // function, unlike e.g. its `BOGUS_COMMENT` case).
                    // Found by the WPT corpus's `webkit02.dat#4`: `<img
                    // src="" border="0" alt="` truncated by EOF inside
                    // the still-open `alt` attribute value must produce
                    // an empty `<body>`, not an `<img>` with the rest of
                    // the document swallowed into `alt`'s value.
                    None => {
                        self.state = State::Data;
                        return Token::Eof;
                    }
                    _ => {
                        self.state = State::BeforeAttributeName;
                    }
                },
            }
        }
    }

    fn flush_text_or_eof(&mut self) -> Token {
        if self.text_buffer.is_empty() {
            Token::Eof
        } else {
            Token::Character(std::mem::take(&mut self.text_buffer))
        }
    }

    fn commit_pending_attr(&mut self) {
        if !self.attr_name.is_empty() {
            let name = std::mem::take(&mut self.attr_name);
            let value = std::mem::take(&mut self.attr_value);
            if !self.tag_attrs.iter().any(|(n, _)| *n == name) {
                self.tag_attrs.push((name, value));
            }
        }
        self.attr_name.clear();
        self.attr_value.clear();
    }

    fn emit_tag(&mut self) -> Token {
        self.commit_pending_attr();
        self.state = State::Data;
        let name = std::mem::take(&mut self.tag_name);
        if self.tag_is_end {
            Token::EndTag { name }
        } else {
            let attrs = std::mem::take(&mut self.tag_attrs);
            self.last_start_tag_name = Some(name.clone());
            Token::StartTag {
                name,
                attrs,
                self_closing: self.tag_self_closing,
            }
        }
    }

    /// Consumes a numeric (`&#…;`/`&#x…;`) or the small named set of
    /// character references this MVP hand-covers (see module docs),
    /// assuming the leading `&` has already been consumed. Falls back to
    /// a literal `&` on no match, per the spec's "ambiguous ampersand"
    /// behavior -- no separate lookahead/backtrack needed since an
    /// unmatched reference is just treated as plain text either way.
    fn consume_character_reference(&mut self, in_attribute: bool) -> String {
        if self.peek() == Some('#') {
            // Looked ahead first, without consuming anything yet: per
            // spec, "absence of digits in numeric character reference"
            // (`&#` or `&#x` with no digits following at all) means
            // this was never a character reference in the first place
            // -- the whole `#`/`x`/whatever comes next must flow back
            // into ordinary tokenization as literal text, the same
            // "no match, leave position alone" contract the named-
            // reference fallback below already follows. Previously
            // this branch consumed `#`/`x` unconditionally and then
            // substituted U+FFFD even when zero digits were found,
            // conflating that case with a numeric reference that *has*
            // digits but resolves to an invalid code point (where
            // U+FFFD is correct) -- found by `tests/wpt_corpus.rs`
            // against the WPT corpus (`&#BAR`, `&#xZOO` were being
            // eaten and replaced with U+FFFD instead of staying
            // literal).
            let hex = matches!(self.input.get(self.pos + 1), Some('x') | Some('X'));
            let digits_start = self.pos + 1 + usize::from(hex);
            let mut end = digits_start;
            while let Some(&c) = self.input.get(end) {
                let ok = if hex {
                    c.is_ascii_hexdigit()
                } else {
                    c.is_ascii_digit()
                };
                if !ok {
                    break;
                }
                end += 1;
            }
            if end == digits_start {
                return "&".to_string();
            }
            let digits: String = self.input[digits_start..end].iter().collect();
            self.pos = end;
            if self.peek() == Some(';') {
                self.advance();
            }
            let code = u32::from_str_radix(&digits, if hex { 16 } else { 10 }).unwrap_or(0xFFFD);
            return resolve_numeric_character_reference(code).to_string();
        }

        // The longest name that matches here, with or without its semicolon.
        let longest = crate::entities::NAMED_REFERENCES
            .iter()
            .map(|(name, _)| name.len())
            .max()
            .unwrap_or(0);
        let available = self.input.len().saturating_sub(self.pos).min(longest);
        let ahead: String = self.input[self.pos..self.pos + available].iter().collect();
        for length in (1..=ahead.chars().count()).rev() {
            let candidate: String = ahead.chars().take(length).collect();
            let Ok(index) = crate::entities::NAMED_REFERENCES
                .binary_search_by(|(name, _)| (*name).cmp(candidate.as_str()))
            else {
                continue;
            };
            let value = crate::entities::NAMED_REFERENCES[index].1;
            let terminated = candidate.ends_with(';');
            // In an attribute, a legacy name with no semicolon followed by `=`
            // or a letter/digit stays literal (`?a=1&copy=2`).
            if !terminated && in_attribute {
                let next = self.input.get(self.pos + length).copied();
                if next.is_some_and(|c| c == '=' || c.is_ascii_alphanumeric()) {
                    continue;
                }
            }
            self.pos += length;
            return value.to_string();
        }

        "&".to_string()
    }

    /// The text of the comment `consume_comment`/`consume_bogus_comment` just ended: what the
    /// tree builder keeps for the few comments a page's scripts read (Lit's markers).
    pub fn last_comment(&self) -> &str {
        &self.last_comment
    }

    fn record_comment(&mut self, start: usize) {
        let raw: String = self.input[start..self.pos.min(self.input.len())]
            .iter()
            .collect();
        let text = ["-->", "--!>", ">"]
            .iter()
            .find_map(|end| raw.strip_suffix(end))
            .unwrap_or(&raw);
        self.last_comment = text.to_string();
    }

    fn consume_comment(&mut self) -> Token {
        let start = self.pos;
        let token = self.consume_comment_text();
        self.record_comment(start);
        token
    }

    fn consume_comment_text(&mut self) -> Token {
        // WHATWG "comment start"/"comment start dash" states: `<!-->`
        // (immediate `>`) and `<!--->` (one extra dash then `>`) abruptly
        // close an empty/near-empty comment right there -- an
        // "abrupt-closing-of-empty-comment" parse error, not a signal to
        // keep scanning forward for a *later* "-->". Without this check
        // the general scan below would treat everything up to the next
        // "-->" occurrence as comment content, silently swallowing real
        // markup in between (e.g. `<!--><div>--<!-->`).
        if self.matches_ahead(">") {
            self.pos += 1;
            self.state = State::Data;
            return Token::Comment;
        }
        if self.matches_ahead("->") {
            self.pos += 2;
            self.state = State::Data;
            return Token::Comment;
        }
        loop {
            if self.matches_ahead("-->") {
                self.pos += 3;
                self.state = State::Data;
                return Token::Comment;
            }
            // WHATWG "comment end bang state": `--!>` (two dashes, a
            // bang, then `>`) is *also* a valid ("incorrectly closed
            // comment" parse error) closing sequence -- e.g.
            // `<!-- BAR --!>BAZ`. Checked before the single-char advance
            // below so it's never mistaken for ordinary content and
            // scanned past.
            if self.matches_ahead("--!>") {
                self.pos += 4;
                self.state = State::Data;
                return Token::Comment;
            }
            if self.peek().is_none() {
                self.state = State::Data;
                return Token::Comment;
            }
            self.advance();
        }
    }

    fn consume_bogus_comment(&mut self) -> Token {
        let start = self.pos;
        let token = self.consume_bogus_comment_text();
        self.record_comment(start);
        token
    }

    fn consume_bogus_comment_text(&mut self) -> Token {
        while !matches!(self.peek(), None | Some('>')) {
            self.advance();
        }
        self.advance();
        self.state = State::Data;
        Token::Comment
    }

    fn consume_doctype(&mut self) -> Token {
        while !matches!(self.peek(), None | Some('>')) {
            self.advance();
        }
        self.advance();
        self.state = State::Data;
        Token::Doctype
    }

    /// `true` if the tokenizer is positioned at `</` followed by (a
    /// case-insensitive match of) the last start tag's name and then a
    /// valid terminator -- the spec's "appropriate end tag token" check,
    /// computed directly by lookahead rather than via the per-character
    /// `*LessThanSign`/`*EndTagOpen`/`*EndTagName` sub-states (see module
    /// docs for why that's a safe simplification here).
    fn matches_appropriate_end_tag_ahead(&self) -> bool {
        let Some(name) = &self.last_start_tag_name else {
            return false;
        };
        if self.input.get(self.pos) != Some(&'<') || self.input.get(self.pos + 1) != Some(&'/') {
            return false;
        }
        let start = self.pos + 2;
        let name_len = name.chars().count();
        if !name.chars().enumerate().all(|(i, c)| {
            self.input
                .get(start + i)
                .is_some_and(|&ic| ic.eq_ignore_ascii_case(&c))
        }) {
            return false;
        }
        // Deliberately excludes `None` (EOF immediately after the
        // matched name, with no `>`/whitespace/`/` at all): per spec,
        // that's an *incomplete* end tag, not an appropriate one --
        // the characters consumed so far belong back in the RAWTEXT/
        // RCDATA content as literal text, not treated as a closing
        // tag. Found by `tests/wpt_corpus.rs` against the WPT corpus:
        // an unclosed `<script></SCRIPT` (no trailing `>`) was
        // silently swallowing the `</SCRIPT` text instead of keeping
        // it as the script's own content.
        matches!(
            self.input.get(start + name_len),
            Some(' ') | Some('\t') | Some('\n') | Some('\x0C') | Some('\r') | Some('/') | Some('>')
        )
    }

    /// Scans past an appropriate end tag's name to its terminating `>`,
    /// per the spec's "attribute value" states: any `>` inside a
    /// single- or double-quoted (bogus, in this position -- an end tag
    /// can't have real attributes) attribute value doesn't terminate
    /// the tag. This is real garbage-in-an-end-tag content (a parse
    /// error, `attributes-in-end-tag`), not attributes actually parsed
    /// into the emitted [`Token::EndTag`] -- only skipped over, matching
    /// what real browsers do with them. Found by the WPT corpus's
    /// `scriptdata01.dat#6` (`</script foo=">" dd>`): a naive "scan to
    /// the first `>`" stopped inside the quoted `">"` value, corrupting
    /// everything after it.
    fn consume_end_tag_simple(&mut self) -> Token {
        let name = self.last_start_tag_name.clone().unwrap_or_default();
        self.pos += 2 + name.chars().count();
        let mut quote: Option<char> = None;
        while let Some(c) = self.advance() {
            match quote {
                Some(q) if c == q => quote = None,
                Some(_) => {}
                None if c == '"' || c == '\'' => quote = Some(c),
                None if c == '>' => break,
                None => {}
            }
        }
        self.state = State::Data;
        Token::EndTag { name }
    }

    fn consume_rawtext_or_rcdata(&mut self, rcdata: bool) -> Token {
        loop {
            match self.peek() {
                None => return self.flush_text_or_eof(),
                Some('<') if self.matches_appropriate_end_tag_ahead() => {
                    if !self.text_buffer.is_empty() {
                        return self.flush_text_or_eof();
                    }
                    return self.consume_end_tag_simple();
                }
                Some('&') if rcdata => {
                    self.advance();
                    let s = self.consume_character_reference(false);
                    self.text_buffer.push_str(&s);
                }
                Some(c) => {
                    self.advance();
                    // Spec: a U+0000 NULL anywhere in RAWTEXT/RCDATA
                    // content is an "unexpected-null-character" parse
                    // error that emits a U+FFFD REPLACEMENT CHARACTER
                    // token instead of the literal NUL (WPT's
                    // `domjs-unsafe.dat`: a raw NUL byte inside
                    // `<script>` content must surface as `�`, not a
                    // silently-passed-through control character).
                    self.text_buffer
                        .push(if c == '\0' { '\u{FFFD}' } else { c });
                }
            }
        }
    }

    /// `<script>`-start-tag-shaped lookahead: `<` + `name` (case
    /// insensitive) + a terminator (whitespace/`/`/`>`) -- the mirror
    /// image of [`Self::matches_appropriate_end_tag_ahead`]'s `</name`
    /// check, used by [`Self::consume_script_data`] to recognize the
    /// literal `<script` marker that starts "script data double escaped"
    /// mode.
    fn matches_start_tag_like_ahead(&self, name: &str) -> bool {
        if self.input.get(self.pos) != Some(&'<') {
            return false;
        }
        let start = self.pos + 1;
        let name_len = name.chars().count();
        if !name.chars().enumerate().all(|(i, c)| {
            self.input
                .get(start + i)
                .is_some_and(|&ic| ic.eq_ignore_ascii_case(&c))
        }) {
            return false;
        }
        matches!(
            self.input.get(start + name_len),
            Some(' ') | Some('\t') | Some('\n') | Some('\x0C') | Some('\r') | Some('/') | Some('>')
        )
    }

    /// WHATWG's "script data state" and its escaped/double-escaped
    /// sub-states (`research/html-parsing.md`): unlike plain RAWTEXT
    /// (`<style>`), `<script>` content recognizes a literal `<!--` as
    /// entering "escaped" mode (used by pages predating `<script>`
    /// support to hide inline script from being rendered as text), and
    /// a further nested `<script`/`</script` pair inside that toggles
    /// "double escaped" mode -- in which even a literal `</script>` is
    /// just text, not a closing tag. Collapsed here into three states
    /// (`Plain`/`Escaped`/`DoubleEscaped`) since blueice only needs the
    /// final text-content/closing-tag-boundary result, not each
    /// intermediate per-character state transition the spec enumerates.
    fn consume_script_data(&mut self) -> Token {
        #[derive(PartialEq, Eq)]
        enum St {
            Plain,
            Escaped,
            DoubleEscaped,
        }
        let mut state = St::Plain;
        loop {
            match state {
                St::Plain => match self.peek() {
                    None => return self.flush_text_or_eof(),
                    Some('<') if self.matches_appropriate_end_tag_ahead() => {
                        if !self.text_buffer.is_empty() {
                            return self.flush_text_or_eof();
                        }
                        return self.consume_end_tag_simple();
                    }
                    Some('<') if self.matches_ahead("<!--") => {
                        self.text_buffer.push_str("<!--");
                        self.pos += 4;
                        state = St::Escaped;
                    }
                    Some(c) => {
                        self.advance();
                        self.text_buffer
                            .push(if c == '\0' { '\u{FFFD}' } else { c });
                    }
                },
                St::Escaped => match self.peek() {
                    None => return self.flush_text_or_eof(),
                    Some('<') if self.matches_appropriate_end_tag_ahead() => {
                        if !self.text_buffer.is_empty() {
                            return self.flush_text_or_eof();
                        }
                        return self.consume_end_tag_simple();
                    }
                    Some('<') if self.matches_start_tag_like_ahead("script") => {
                        for _ in 0.."<script".chars().count() {
                            let c = self.advance().unwrap();
                            self.text_buffer.push(c);
                        }
                        state = St::DoubleEscaped;
                    }
                    Some('-') if self.matches_ahead("-->") => {
                        self.text_buffer.push_str("-->");
                        self.pos += 3;
                        state = St::Plain;
                    }
                    Some(c) => {
                        self.advance();
                        self.text_buffer
                            .push(if c == '\0' { '\u{FFFD}' } else { c });
                    }
                },
                St::DoubleEscaped => match self.peek() {
                    None => return self.flush_text_or_eof(),
                    Some('<') if self.matches_appropriate_end_tag_ahead() => {
                        for _ in 0.."</script".chars().count() {
                            let c = self.advance().unwrap();
                            self.text_buffer.push(c);
                        }
                        state = St::Escaped;
                    }
                    Some('-') if self.matches_ahead("-->") => {
                        self.text_buffer.push_str("-->");
                        self.pos += 3;
                        state = St::Plain;
                    }
                    Some(c) => {
                        self.advance();
                        self.text_buffer
                            .push(if c == '\0' { '\u{FFFD}' } else { c });
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokenize_all(input: &str) -> Vec<Token> {
        let mut t = Tokenizer::new(input);
        let mut tokens = Vec::new();
        loop {
            let tok = t.next_token();
            let is_eof = tok == Token::Eof;
            tokens.push(tok);
            if is_eof {
                break;
            }
        }
        tokens
    }

    fn start(name: &str, attrs: &[(&str, &str)]) -> Token {
        Token::StartTag {
            name: name.to_string(),
            attrs: attrs
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            self_closing: false,
        }
    }

    fn end(name: &str) -> Token {
        Token::EndTag {
            name: name.to_string(),
        }
    }

    fn text(s: &str) -> Token {
        Token::Character(s.to_string())
    }

    #[test]
    fn simple_element_with_attribute_and_text() {
        let tokens = tokenize_all(r#"<div class="a">hi</div>"#);
        assert_eq!(
            tokens,
            vec![
                start("div", &[("class", "a")]),
                text("hi"),
                end("div"),
                Token::Eof
            ]
        );
    }

    #[test]
    fn self_closing_flag_is_recorded() {
        let tokens = tokenize_all("<br/>");
        assert_eq!(
            tokens,
            vec![
                Token::StartTag {
                    name: "br".to_string(),
                    attrs: vec![],
                    self_closing: true,
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn unquoted_attribute_value() {
        let tokens = tokenize_all("<input type=text>");
        assert_eq!(
            tokens,
            vec![start("input", &[("type", "text")]), Token::Eof]
        );
    }

    #[test]
    fn single_quoted_attribute_value() {
        let tokens = tokenize_all("<a href='x'>t</a>");
        assert_eq!(
            tokens,
            vec![
                start("a", &[("href", "x")]),
                text("t"),
                end("a"),
                Token::Eof
            ]
        );
    }

    #[test]
    fn multiple_attributes_and_duplicate_is_dropped() {
        let tokens = tokenize_all(r#"<div id="a" class="b" id="c">"#);
        assert_eq!(
            tokens,
            vec![start("div", &[("id", "a"), ("class", "b")]), Token::Eof]
        );
    }

    #[test]
    fn tag_and_attribute_names_are_lowercased() {
        let tokens = tokenize_all(r#"<DIV CLASS="x"></DIV>"#);
        assert_eq!(
            tokens,
            vec![start("div", &[("class", "x")]), end("div"), Token::Eof]
        );
    }

    #[test]
    fn comment_produces_a_token_but_no_content() {
        let tokens = tokenize_all("a<!-- hi -- there -->b");
        assert_eq!(
            tokens,
            vec![text("a"), Token::Comment, text("b"), Token::Eof]
        );
    }

    #[test]
    fn doctype_produces_a_token() {
        let tokens = tokenize_all("<!DOCTYPE html><p>x</p>");
        assert_eq!(
            tokens,
            vec![
                Token::Doctype,
                start("p", &[]),
                text("x"),
                end("p"),
                Token::Eof
            ]
        );
    }

    #[test]
    fn bogus_comment_from_bang_not_comment_or_doctype() {
        let tokens = tokenize_all("<![CDATA[x]]>y");
        assert_eq!(tokens, vec![Token::Comment, text("y"), Token::Eof]);
    }

    #[test]
    fn bogus_comment_from_question_mark() {
        let tokens = tokenize_all("<?xml version='1.0'?>y");
        assert_eq!(tokens, vec![Token::Comment, text("y"), Token::Eof]);
    }

    #[test]
    fn stray_end_tag_with_no_name_is_ignored() {
        let tokens = tokenize_all("a</>b");
        assert_eq!(tokens, vec![text("a"), text("b"), Token::Eof]);
    }

    #[test]
    fn named_character_references() {
        let tokens = tokenize_all("a &amp; &lt;&gt; &quot;&apos;&nbsp;b");
        assert_eq!(tokens, vec![text("a & <> \"'\u{A0}b"), Token::Eof]);
    }

    #[test]
    fn numeric_and_hex_character_references() {
        let tokens = tokenize_all("&#65;&#x41;");
        assert_eq!(tokens, vec![text("AA"), Token::Eof]);
    }

    #[test]
    fn ambiguous_ampersand_is_literal() {
        let tokens = tokenize_all("Q&A team");
        assert_eq!(
            tokens,
            vec![text("Q&A team"), Token::Eof],
            "no semicolon-terminated match should just be literal text"
        );
    }

    #[test]
    fn character_reference_in_attribute_value() {
        let tokens = tokenize_all(r#"<a href="?a=1&amp;b=2">x</a>"#);
        assert_eq!(
            tokens,
            vec![
                start("a", &[("href", "?a=1&b=2")]),
                text("x"),
                end("a"),
                Token::Eof
            ]
        );
    }

    /// The tokenizer alone never switches content model on its own -- per
    /// the module docs, that's the tree builder's job (it calls
    /// `set_content_model` right after seeing the relevant start tag, the
    /// same way Gecko/Blink let their tree builders drive tokenizer
    /// state). These tests drive that handshake manually to exercise the
    /// tokenizer's RAWTEXT/RCDATA consumption in isolation.
    fn tokenize_with_content_switch(input: &str, tag: &str, model: ContentModel) -> Vec<Token> {
        let mut t = Tokenizer::new(input);
        let mut tokens = Vec::new();
        loop {
            let tok = t.next_token();
            let is_eof = tok == Token::Eof;
            let is_target_start = matches!(&tok, Token::StartTag { name, .. } if name == tag);
            tokens.push(tok);
            if is_target_start {
                t.set_content_model(model);
            }
            if is_eof {
                break;
            }
        }
        tokens
    }

    #[test]
    fn rawtext_script_content_is_opaque() {
        let tokens = tokenize_with_content_switch(
            "<script>if (a < b) { x(); }</script>done",
            "script",
            ContentModel::Rawtext,
        );
        assert_eq!(
            tokens,
            vec![
                start("script", &[]),
                text("if (a < b) { x(); }"),
                end("script"),
                text("done"),
                Token::Eof
            ]
        );
    }

    #[test]
    fn rawtext_does_not_process_character_references() {
        let tokens = tokenize_with_content_switch(
            "<style>a &amp; b</style>",
            "style",
            ContentModel::Rawtext,
        );
        assert_eq!(
            tokens,
            vec![
                start("style", &[]),
                text("a &amp; b"),
                end("style"),
                Token::Eof
            ]
        );
    }

    #[test]
    fn rcdata_title_processes_character_references() {
        let tokens =
            tokenize_with_content_switch("<title>A &amp; B</title>", "title", ContentModel::Rcdata);
        assert_eq!(
            tokens,
            vec![start("title", &[]), text("A & B"), end("title"), Token::Eof]
        );
    }

    #[test]
    fn rawtext_end_tag_requires_matching_name() {
        let tokens = tokenize_with_content_switch(
            "<script>a</b>c</script>",
            "script",
            ContentModel::Rawtext,
        );
        assert_eq!(
            tokens,
            vec![
                start("script", &[]),
                text("a</b>c"),
                end("script"),
                Token::Eof
            ]
        );
    }

    #[test]
    fn an_end_tag_like_sequence_truncated_by_eof_is_kept_as_literal_text() {
        // Regression test for a real bug the WPT tree-construction
        // corpus run found: `</script` with no trailing `>` (input
        // ends right there) was wrongly accepted as a complete,
        // "appropriate" end tag -- per spec, hitting EOF immediately
        // after the matched name (no `>`/whitespace/`/`) means the
        // characters consumed so far belong back in the script's own
        // text content, not treated as a closing tag.
        let tokens =
            tokenize_with_content_switch("<script></SCRIPT", "script", ContentModel::Rawtext);
        assert_eq!(
            tokens,
            vec![start("script", &[]), text("</SCRIPT"), Token::Eof]
        );
    }

    #[test]
    fn an_end_tag_with_a_quoted_value_containing_a_literal_gt_is_not_truncated_early() {
        // WPT `scriptdata01.dat#6`: `</script foo=">" dd>BAR` -- a
        // literal `>` inside the (bogus, ignored) quoted attribute value
        // must not be mistaken for the end tag's own terminator; only
        // the real, unquoted `>` after ` dd` closes it, leaving "BAR" as
        // separate text content afterward.
        let tokens = tokenize_with_content_switch(
            r#"<script></script foo=">" dd>BAR"#,
            "script",
            ContentModel::Rawtext,
        );
        assert_eq!(
            tokens,
            vec![start("script", &[]), end("script"), text("BAR"), Token::Eof]
        );
    }

    #[test]
    fn eof_mid_tag_discards_it_rather_than_emitting_a_truncated_tag() {
        // Corrected per spec's "eof-in-tag" parse error (see
        // `consume_tag`'s EOF arms' own doc comment): every tag-parsing
        // sub-state discards the in-progress tag on EOF rather than
        // emitting whatever had been accumulated so far -- this
        // previously (incorrectly) asserted the opposite, before
        // `webkit02.dat#4` surfaced the real-world consequence (an
        // unterminated quoted attribute value swallowing the rest of
        // the document into that attribute instead of abandoning the
        // tag).
        let tokens = tokenize_all("<div class=\"x\"");
        assert_eq!(tokens, vec![Token::Eof]);
    }

    #[test]
    fn eof_inside_a_quoted_attribute_value_discards_the_whole_tag() {
        // WPT `webkit02.dat#4`: the rest of the document (everything
        // after the unterminated `alt="`) is consumed as part of the
        // still-open double-quoted attribute value, which never closes
        // before EOF -- the entire `<img>` tag is discarded, not
        // emitted with a garbage `alt` value containing markup text.
        let tokens = tokenize_all(r#"<img src="" border="0" alt=""#);
        assert_eq!(tokens, vec![Token::Eof]);
    }

    #[test]
    fn eof_mid_rawtext_flushes_pending_text() {
        let tokens = tokenize_all("<script>a");
        assert_eq!(tokens, vec![start("script", &[]), text("a"), Token::Eof]);
    }

    #[test]
    fn lone_lt_and_lone_end_slash_at_eof_are_literal() {
        assert_eq!(tokenize_all("a<"), vec![text("a"), text("<"), Token::Eof]);
        assert_eq!(tokenize_all("a</"), vec![text("a"), text("</"), Token::Eof]);
    }

    #[test]
    fn invalid_tag_open_char_is_literal() {
        // the '<' is flushed as its own text run (buffer was already
        // non-empty from "a") before TagOpen decides '3' isn't a valid
        // tag start and falls back to treating "<3b" as literal text.
        let tokens = tokenize_all("a<3b");
        assert_eq!(tokens, vec![text("a"), text("<3b"), Token::Eof]);
    }

    #[test]
    fn end_tag_open_with_invalid_char_is_bogus_comment() {
        let tokens = tokenize_all("a</3>b");
        assert_eq!(
            tokens,
            vec![text("a"), Token::Comment, text("b"), Token::Eof]
        );
    }

    #[test]
    fn eof_mid_tag_name_discards_the_tag() {
        // Corrected per the "eof-in-tag" spec error -- see
        // `consume_tag`'s EOF arms' doc comment.
        let tokens = tokenize_all("<di");
        assert_eq!(tokens, vec![Token::Eof]);
    }

    #[test]
    fn eof_before_attribute_name_discards_the_tag() {
        let tokens = tokenize_all("<div ");
        assert_eq!(tokens, vec![Token::Eof]);
    }

    #[test]
    fn after_attribute_name_starts_a_new_attribute_without_whitespace_state_loop() {
        // whitespace after `a` enters AfterAttributeName; `b` then starts a
        // second attribute directly (the "_ =>" arm of AfterAttributeName).
        let tokens = tokenize_all("<div a b=\"1\">");
        assert_eq!(
            tokens,
            vec![start("div", &[("a", ""), ("b", "1")]), Token::Eof]
        );
    }

    #[test]
    fn eof_after_equals_with_no_value_discards_the_tag() {
        let tokens = tokenize_all("<div a=");
        assert_eq!(tokens, vec![Token::Eof]);
    }

    #[test]
    fn eof_mid_double_quoted_value_discards_the_tag() {
        let tokens = tokenize_all(r#"<div a="unterminated"#);
        assert_eq!(tokens, vec![Token::Eof]);
    }

    #[test]
    fn eof_mid_single_quoted_value_discards_the_tag() {
        let tokens = tokenize_all("<div a='unterminated");
        assert_eq!(tokens, vec![Token::Eof]);
    }

    #[test]
    fn character_reference_in_unquoted_attribute_value() {
        let tokens = tokenize_all("<div a=x&amp;y>");
        assert_eq!(tokens, vec![start("div", &[("a", "x&y")]), Token::Eof]);
    }

    #[test]
    fn self_closing_slash_right_after_quoted_value() {
        let tokens = tokenize_all(r#"<br a="x"/>"#);
        assert_eq!(
            tokens,
            vec![
                Token::StartTag {
                    name: "br".to_string(),
                    attrs: vec![("a".to_string(), "x".to_string())],
                    self_closing: true,
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn garbage_right_after_quoted_value_reconsumes_as_new_attribute() {
        let tokens = tokenize_all(r#"<div a="x"b="y">"#);
        assert_eq!(
            tokens,
            vec![start("div", &[("a", "x"), ("b", "y")]), Token::Eof]
        );
    }

    #[test]
    fn slash_not_followed_by_gt_is_not_self_closing() {
        let tokens = tokenize_all("<br/ >");
        assert_eq!(
            tokens,
            vec![
                Token::StartTag {
                    name: "br".to_string(),
                    attrs: vec![],
                    self_closing: false,
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn numeric_character_reference_with_no_digits_is_kept_as_literal_text() {
        // Was previously (incorrectly) replaced with U+FFFD -- per
        // spec, "absence of digits in numeric character reference"
        // means this was never a character reference at all, so
        // `&#;` must survive completely unchanged as literal text,
        // not have `&#` silently swallowed and replaced. Confirmed
        // against the WPT tree-construction corpus (`entities01.dat`):
        // `&#BAR`, `&#xZOO`, `&#XZOO` are all expected to stay
        // literal for the same reason.
        let tokens = tokenize_all("a&#;b");
        assert_eq!(tokens, vec![text("a&#;b"), Token::Eof]);
    }

    #[test]
    fn numeric_character_reference_with_a_hex_prefix_but_no_digits_is_kept_as_literal_text() {
        let tokens = tokenize_all("FOO&#xZOO");
        assert_eq!(tokens, vec![text("FOO&#xZOO"), Token::Eof]);
    }

    #[test]
    fn a_real_numeric_character_reference_still_resolves_normally() {
        // Guards against the fix above over-correcting: a numeric
        // reference that *does* have digits must still resolve.
        let tokens = tokenize_all("&#65;&#x41;");
        assert_eq!(tokens, vec![text("AA"), Token::Eof]);
    }

    #[test]
    fn null_numeric_character_reference_becomes_replacement_character() {
        let tokens = tokenize_all("FOO&#x0000;ZOO");
        assert_eq!(tokens, vec![text("FOO\u{FFFD}ZOO"), Token::Eof]);
    }

    #[test]
    fn a_raw_null_byte_in_data_state_is_emitted_literally() {
        // Unlike RAWTEXT/RCDATA/script-data, plain "data state" does not
        // substitute U+FFFD for U+0000 at the tokenizer level -- it's
        // tree construction's job to ignore the literal NULL character
        // token in the insertion modes that care (`tree_builder.rs`).
        let tokens = tokenize_all("FOO\u{0}ZOO");
        assert_eq!(tokens, vec![text("FOO\u{0}ZOO"), Token::Eof]);
    }

    #[test]
    fn a_raw_null_byte_in_rawtext_content_becomes_a_replacement_character() {
        let mut t = Tokenizer::new("a='\u{0}'</script>");
        t.set_content_model(ContentModel::Rawtext);
        t.last_start_tag_name = Some("script".to_string());
        assert_eq!(t.next_token(), text("a='\u{FFFD}'"));
    }

    #[test]
    fn a_crlf_pair_is_normalized_to_a_single_line_feed() {
        let tokens = tokenize_all("a\r\nb");
        assert_eq!(tokens, vec![text("a\nb"), Token::Eof]);
    }

    #[test]
    fn a_lone_carriage_return_is_normalized_to_a_line_feed() {
        let tokens = tokenize_all("a\rb");
        assert_eq!(tokens, vec![text("a\nb"), Token::Eof]);
    }

    #[test]
    fn c1_control_numeric_references_use_the_windows_1252_compatibility_table() {
        // A handful of spot checks across the legacy remapping table,
        // not the full 32-entry range -- `entities01.dat` in the WPT
        // corpus covers the rest.
        assert_eq!(resolve_numeric_character_reference(0x80), '\u{20AC}'); // €
        assert_eq!(resolve_numeric_character_reference(0x9A), '\u{0161}'); // š
        assert_eq!(resolve_numeric_character_reference(0x9F), '\u{0178}'); // Ÿ
    }

    #[test]
    fn c1_control_slots_absent_from_the_table_keep_their_raw_code_point() {
        // 0x81, 0x8D, 0x8F, 0x90, 0x9D are deliberately not remapped
        // by the spec's own table -- must resolve to the raw C1
        // control character, not U+FFFD or a wrong substitution.
        for code in [0x81, 0x8D, 0x8F, 0x90, 0x9D] {
            assert_eq!(
                resolve_numeric_character_reference(code),
                char::from_u32(code).unwrap()
            );
        }
    }

    #[test]
    fn surrogate_and_out_of_range_numeric_references_become_replacement_character() {
        assert_eq!(resolve_numeric_character_reference(0xD800), '\u{FFFD}');
        assert_eq!(resolve_numeric_character_reference(0x110000), '\u{FFFD}');
    }

    #[test]
    fn appropriate_end_tag_check_false_with_no_prior_start_tag() {
        // No start tag has ever been seen, so nothing can be an
        // "appropriate" end tag -- exercised directly since content-model
        // switching (and thus RAWTEXT/RCDATA scanning) is normally only
        // ever entered right after a StartTag token in real usage.
        let mut t = Tokenizer::new("</x>done");
        t.set_content_model(ContentModel::Rawtext);
        assert_eq!(t.next_token(), text("</x>done"));
        assert_eq!(t.next_token(), Token::Eof);
    }

    #[test]
    fn attribute_with_no_value_and_trailing_slash_before_gt() {
        let tokens = tokenize_all("<input disabled />");
        assert_eq!(
            tokens,
            vec![
                Token::StartTag {
                    name: "input".to_string(),
                    attrs: vec![("disabled".to_string(), String::new())],
                    self_closing: true,
                },
                Token::Eof
            ]
        );
    }

    #[test]
    fn the_full_named_reference_table_is_decoded() {
        let tokens = tokenize_all("&copy; &hellip; &rarr; &eacute; &frac12; &NotEqualTilde; &lt");
        assert_eq!(
            tokens,
            vec![
                text("\u{a9} \u{2026} \u{2192} \u{e9} \u{bd} \u{2242}\u{338} <"),
                Token::Eof
            ]
        );
    }

    #[test]
    fn legacy_names_without_a_semicolon_decode_in_text_but_not_before_alphanumerics_in_attributes()
    {
        assert_eq!(
            tokenize_all("a&copy b &notit; c"),
            vec![text("a\u{a9} b \u{ac}it; c"), Token::Eof],
            "&not is a legacy name, so `&notit;` is the symbol then `it;`"
        );
        let tokens = tokenize_all(r#"<a href="?a=1&copy=2&amp;b=3&copy;">x</a>"#);
        let Token::StartTag { attrs, .. } = &tokens[0] else {
            panic!("a start tag first");
        };
        assert_eq!(attrs[0].1, "?a=1&copy=2&b=3\u{a9}");
    }
}
