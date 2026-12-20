//! Written Book JSON Chat Component Parser & Span Wrapper (`GuiScreenBook.java`)

use super::{
    BOOK_TEXT_WRAP_WIDTH, BookJsonClick, BookJsonHover, BookJsonSpan, get_format_from_string, size_string_to_width,
    wrap_book_text,
};
use crate::quad::measure_unicode_text;

const MAX_BOOK_JSON_DEPTH: usize = 32;

#[derive(Debug, Clone)]
enum BookJsonVal {
    Null,
    Bool(bool),
    Number(String),
    Str(String),
    Array(Vec<BookJsonVal>),
    Object(Vec<(String, BookJsonVal)>),
}

impl BookJsonVal {
    fn get(&self, key: &str) -> Option<&BookJsonVal> {
        if let Self::Object(entries) = self {
            entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
        } else {
            None
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_string_or_number(&self) -> Option<String> {
        match self {
            Self::Str(s) => Some(s.clone()),
            Self::Number(n) => Some(n.clone()),
            Self::Bool(b) => Some(b.to_string()),
            _ => None,
        }
    }
}

struct JsonCursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonCursor<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Option<BookJsonVal> {
        if depth >= MAX_BOOK_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'"' => self.parse_string().map(BookJsonVal::Str),
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b't' => self.expect_lit(b"true").then_some(BookJsonVal::Bool(true)),
            b'f' => self.expect_lit(b"false").then_some(BookJsonVal::Bool(false)),
            b'n' => self.expect_lit(b"null").then_some(BookJsonVal::Null),
            b'-' | b'0'..=b'9' => self.parse_number().map(BookJsonVal::Number),
            _ => None,
        }
    }

    fn expect_lit(&mut self, lit: &[u8]) -> bool {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code)
                            && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                        {
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if (0xDC00..=0xDFFF).contains(&low) {
                                let cp = 0x10000
                                    + ((u32::from(code) - 0xD800) << 10)
                                    + (u32::from(low) - 0xDC00);
                                if let Some(ch) = char::from_u32(cp) {
                                    out.push(ch);
                                }
                            }
                        } else if let Some(ch) = char::from_u32(u32::from(code)) {
                            out.push(ch);
                        }
                    }
                    _ => return None,
                }
            } else if b < 0x20 {
                return None;
            } else {
                let s = std::str::from_utf8(&self.bytes[self.pos..]).ok()?;
                let ch = s.chars().next()?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        let hex = self.bytes.get(self.pos..self.pos + 4)?;
        let s = std::str::from_utf8(hex).ok()?;
        let val = u16::from_str_radix(s, 16).ok()?;
        self.pos += 4;
        Some(val)
    }

    fn parse_number(&mut self) -> Option<String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while let Some(b'0'..=b'9') = self.peek() {
            self.pos += 1;
        }
        if self.pos == digits_start {
            return None;
        }
        if self.peek() == Some(b'.') {
            self.pos += 1;
            let frac_start = self.pos;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return None;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while let Some(b'0'..=b'9') = self.peek() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return None;
            }
        }
        std::str::from_utf8(&self.bytes[start..self.pos])
            .ok()
            .map(ToOwned::to_owned)
    }

    fn parse_array(&mut self, depth: usize) -> Option<BookJsonVal> {
        self.pos += 1; // skip '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Some(BookJsonVal::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(BookJsonVal::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Option<BookJsonVal> {
        self.pos += 1; // skip '{'
        let mut entries = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            return Some(BookJsonVal::Object(entries));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return None;
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            entries.push((key, val));
            self.skip_ws();
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(BookJsonVal::Object(entries));
                }
                _ => return None,
            }
        }
    }
}

fn parse_book_json_val(input: &str) -> Option<BookJsonVal> {
    let mut cur = JsonCursor::new(input);
    let val = cur.parse_value(0)?;
    cur.skip_ws();
    if cur.pos == cur.bytes.len() {
        Some(val)
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct BookInheritedStyle {
    color: Option<char>,
    bold: Option<bool>,
    italic: Option<bool>,
    underlined: Option<bool>,
    strikethrough: Option<bool>,
    obfuscated: Option<bool>,
}

impl BookInheritedStyle {
    fn formatting_prefix(self) -> String {
        let mut out = String::new();
        if let Some(c) = self.color {
            out.push('§');
            out.push(c);
        }
        if self.bold == Some(true) {
            out.push_str("§l");
        }
        if self.italic == Some(true) {
            out.push_str("§o");
        }
        if self.underlined == Some(true) {
            out.push_str("§n");
        }
        if self.strikethrough == Some(true) {
            out.push_str("§m");
        }
        if self.obfuscated == Some(true) {
            out.push_str("§k");
        }
        out
    }

    fn merge_from_object(mut self, obj: &BookJsonVal) -> Self {
        if let Some(color_name) = obj.get("color").and_then(BookJsonVal::as_str) {
            if color_name.eq_ignore_ascii_case("reset") {
                self = Self::default();
            } else if let Some(code) = json_color_name_to_code(color_name) {
                self.color = Some(code);
            }
        }
        if let Some(b) = obj.get("bold").and_then(BookJsonVal::as_bool) {
            self.bold = Some(b);
        }
        if let Some(b) = obj.get("italic").and_then(BookJsonVal::as_bool) {
            self.italic = Some(b);
        }
        if let Some(b) = obj.get("underlined").and_then(BookJsonVal::as_bool) {
            self.underlined = Some(b);
        }
        if let Some(b) = obj.get("strikethrough").and_then(BookJsonVal::as_bool) {
            self.strikethrough = Some(b);
        }
        if let Some(b) = obj.get("obfuscated").and_then(BookJsonVal::as_bool) {
            self.obfuscated = Some(b);
        }
        self
    }
}

fn json_color_name_to_code(name: &str) -> Option<char> {
    match name.to_ascii_lowercase().as_str() {
        "black" => Some('0'),
        "dark_blue" => Some('1'),
        "dark_green" => Some('2'),
        "dark_aqua" => Some('3'),
        "dark_red" => Some('4'),
        "dark_purple" => Some('5'),
        "gold" => Some('6'),
        "gray" => Some('7'),
        "dark_gray" => Some('8'),
        "blue" => Some('9'),
        "green" => Some('a'),
        "aqua" => Some('b'),
        "red" => Some('c'),
        "light_purple" => Some('d'),
        "yellow" => Some('e'),
        "white" => Some('f'),
        _ => None,
    }
}

fn parse_click_event(val: &BookJsonVal) -> Option<BookJsonClick> {
    let action = val.get("action")?.as_str()?;
    let value = val.get("value")?.as_string_or_number()?;
    match action {
        "open_url" => Some(BookJsonClick::OpenUrl(value)),
        "run_command" => Some(BookJsonClick::RunCommand(value)),
        "change_page" => {
            let page_one_based: usize = value.trim().parse().ok()?;
            page_one_based
                .checked_sub(1)
                .map(BookJsonClick::ChangePage)
        }
        _ => None,
    }
}

fn parse_hover_event(val: &BookJsonVal, depth: usize) -> Option<BookJsonHover> {
    if depth >= MAX_BOOK_JSON_DEPTH {
        return None;
    }
    let action = val.get("action")?.as_str()?;
    let value = val.get("value")?;
    match action {
        "show_text" => {
            let mut spans = Vec::new();
            flatten_book_component(value, BookInheritedStyle::default(), None, None, depth + 1, &mut spans);
            let mut combined = String::new();
            for s in &spans {
                combined.push_str(&s.formatted_text);
            }
            let lines: Vec<String> = combined.split('\n').map(ToOwned::to_owned).collect();
            Some(BookJsonHover::ShowText(lines))
        }
        "show_item" => Some(BookJsonHover::ShowItem(extract_plain_component_text(
            value,
            depth + 1,
        ))),
        "show_entity" => Some(BookJsonHover::ShowEntity(extract_plain_component_text(
            value,
            depth + 1,
        ))),
        "show_achievement" => Some(BookJsonHover::ShowAchievement(
            extract_plain_component_text(value, depth + 1),
        )),
        _ => None,
    }
}

fn extract_plain_component_text(val: &BookJsonVal, depth: usize) -> String {
    if depth >= MAX_BOOK_JSON_DEPTH {
        return String::new();
    }
    match val {
        BookJsonVal::Str(s) => s.clone(),
        BookJsonVal::Number(n) => n.clone(),
        BookJsonVal::Bool(b) => b.to_string(),
        BookJsonVal::Null => String::new(),
        BookJsonVal::Array(arr) => arr
            .iter()
            .map(|v| extract_plain_component_text(v, depth + 1))
            .collect(),
        BookJsonVal::Object(_) => {
            let mut out = String::new();
            if let Some(t) = val.get("text").and_then(BookJsonVal::as_string_or_number) {
                out.push_str(&t);
            }
            if let Some(BookJsonVal::Array(extra)) = val.get("extra") {
                for child in extra {
                    out.push_str(&extract_plain_component_text(child, depth + 1));
                }
            }
            out
        }
    }
}

fn flatten_book_component(
    val: &BookJsonVal,
    parent_style: BookInheritedStyle,
    parent_click: Option<&BookJsonClick>,
    parent_hover: Option<&BookJsonHover>,
    depth: usize,
    out: &mut Vec<BookJsonSpan>,
) {
    if depth >= MAX_BOOK_JSON_DEPTH {
        return;
    }
    match val {
        BookJsonVal::Null => {}
        BookJsonVal::Bool(b) => {
            let text = format!("{}{b}", parent_style.formatting_prefix());
            out.push(BookJsonSpan {
                formatted_text: text,
                click_event: parent_click.cloned(),
                hover_event: parent_hover.cloned(),
            });
        }
        BookJsonVal::Number(n) => {
            let text = format!("{}{n}", parent_style.formatting_prefix());
            out.push(BookJsonSpan {
                formatted_text: text,
                click_event: parent_click.cloned(),
                hover_event: parent_hover.cloned(),
            });
        }
        BookJsonVal::Str(s) => {
            if !s.is_empty() {
                let text = format!("{}{s}", parent_style.formatting_prefix());
                out.push(BookJsonSpan {
                    formatted_text: text,
                    click_event: parent_click.cloned(),
                    hover_event: parent_hover.cloned(),
                });
            }
        }
        BookJsonVal::Array(arr) => {
            // Exact vanilla IChatComponent.Serializer: first element establishes base style/events for siblings.
            let Some((first, rest)) = arr.split_first() else {
                return;
            };
            let sibling_style = if matches!(first, BookJsonVal::Object(_)) {
                parent_style.merge_from_object(first)
            } else {
                parent_style
            };
            let sibling_click = first
                .get("clickEvent")
                .and_then(parse_click_event)
                .or_else(|| parent_click.cloned());
            let sibling_hover = first
                .get("hoverEvent")
                .and_then(|h| parse_hover_event(h, depth + 1))
                .or_else(|| parent_hover.cloned());

            flatten_book_component(first, parent_style, parent_click, parent_hover, depth + 1, out);
            for sib in rest {
                flatten_book_component(
                    sib,
                    sibling_style,
                    sibling_click.as_ref(),
                    sibling_hover.as_ref(),
                    depth + 1,
                    out,
                );
            }
        }
        BookJsonVal::Object(_) => {
            let style = parent_style.merge_from_object(val);
            let click = val
                .get("clickEvent")
                .and_then(parse_click_event)
                .or_else(|| parent_click.cloned());
            let hover = val
                .get("hoverEvent")
                .and_then(|h| parse_hover_event(h, depth + 1))
                .or_else(|| parent_hover.cloned());

            if let Some(text_raw) = val.get("text").and_then(BookJsonVal::as_string_or_number)
                && !text_raw.is_empty()
            {
                let formatted_text = format!("{}{text_raw}", style.formatting_prefix());
                out.push(BookJsonSpan {
                    formatted_text,
                    click_event: click.clone(),
                    hover_event: hover.clone(),
                });
            } else if let Some(key) = val.get("translate").and_then(BookJsonVal::as_str) {
                let template = crate::i18n_bridge::tr(key, key).into_owned();
                let with_args: &[BookJsonVal] = match val.get("with") {
                    Some(BookJsonVal::Array(args)) => args.as_slice(),
                    _ => &[],
                };
                expand_translate_spans(
                    &template,
                    with_args,
                    style,
                    click.as_ref(),
                    hover.as_ref(),
                    depth + 1,
                    out,
                );
            } else if let Some(score_val) = val
                .get("score")
                .and_then(|s| s.get("value"))
                .and_then(BookJsonVal::as_string_or_number)
            {
                if !score_val.is_empty() {
                    out.push(BookJsonSpan {
                        formatted_text: format!("{}{score_val}", style.formatting_prefix()),
                        click_event: click.clone(),
                        hover_event: hover.clone(),
                    });
                }
            } else if let Some(sel) = val.get("selector").and_then(BookJsonVal::as_str)
                && !sel.is_empty()
            {
                out.push(BookJsonSpan {
                    formatted_text: format!("{}{sel}", style.formatting_prefix()),
                    click_event: click.clone(),
                    hover_event: hover.clone(),
                });
            }

            if let Some(BookJsonVal::Array(extra)) = val.get("extra") {
                for child in extra {
                    flatten_book_component(
                        child,
                        style,
                        click.as_ref(),
                        hover.as_ref(),
                        depth + 1,
                        out,
                    );
                }
            }
        }
    }
}

fn expand_translate_spans(
    template: &str,
    with_args: &[BookJsonVal],
    style: BookInheritedStyle,
    click: Option<&BookJsonClick>,
    hover: Option<&BookJsonHover>,
    depth: usize,
    out: &mut Vec<BookJsonSpan>,
) {
    let bytes = template.as_bytes();
    let mut i = 0usize;
    let mut literal = String::new();
    let mut seq_idx = 0usize;

    let flush_lit = |lit: &mut String, out: &mut Vec<BookJsonSpan>| {
        if !lit.is_empty() {
            out.push(BookJsonSpan {
                formatted_text: format!("{}{}", style.formatting_prefix(), lit),
                click_event: click.cloned(),
                hover_event: hover.cloned(),
            });
            lit.clear();
        }
    };

    while i < bytes.len() {
        if bytes[i] == b'%' {
            if bytes.get(i + 1) == Some(&b'%') {
                literal.push('%');
                i += 2;
                continue;
            }
            if bytes.get(i + 1) == Some(&b's') {
                flush_lit(&mut literal, out);
                if let Some(arg) = with_args.get(seq_idx) {
                    flatten_book_component(arg, style, click, hover, depth + 1, out);
                }
                seq_idx += 1;
                i += 2;
                continue;
            }
            // Positional `%<n>$s`
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 && bytes.get(j..j + 2) == Some(b"$s") {
                if let Ok(pos_1) = template[i + 1..j].parse::<usize>()
                    && pos_1 >= 1
                {
                    flush_lit(&mut literal, out);
                    if let Some(arg) = with_args.get(pos_1 - 1) {
                        flatten_book_component(arg, style, click, hover, depth + 1, out);
                    }
                    i = j + 2;
                    continue;
                }
            }
        }
        let s = &template[i..];
        let Some(ch) = s.chars().next() else {
            break;
        };
        literal.push(ch);
        i += ch.len_utf8();
    }
    flush_lit(&mut literal, out);
}

/// Splits flattened [`BookJsonSpan`]s to `max_width_px` matching vanilla 1.8.9
/// `GuiUtilRenderComponents.splitText(comp, 116, font, true, true)` (`GuiUtilRenderComponents.java:16-85`).
fn wrap_book_json_spans(spans: Vec<BookJsonSpan>, max_width_px: i32) -> Vec<Vec<BookJsonSpan>> {
    let max_w = max_width_px.max(1);
    let mut lines: Vec<Vec<BookJsonSpan>> = Vec::new();
    let mut cur_line: Vec<BookJsonSpan> = Vec::new();
    let mut cur_w: i32 = 0;

    let mut queue: std::collections::VecDeque<BookJsonSpan> = spans.into();

    while let Some(span) = queue.pop_front() {
        let mut text = span.formatted_text;
        let click = span.click_event;
        let hover = span.hover_event;

        let mut force_newline = false;
        if let Some(nl_pos) = text.find('\n') {
            let carried = get_format_from_string(&text[..nl_pos]);
            let rest = format!("{carried}{}", &text[nl_pos + 1..]);
            queue.push_front(BookJsonSpan {
                formatted_text: rest,
                click_event: click.clone(),
                hover_event: hover.clone(),
            });
            text.truncate(nl_pos);
            force_newline = true;
        }

        let span_w = measure_unicode_text(1.0, &text).round() as i32;
        if cur_w + span_w <= max_w {
            if !text.is_empty() {
                cur_line.push(BookJsonSpan {
                    formatted_text: text,
                    click_event: click,
                    hover_event: hover,
                });
                cur_w += span_w;
            }
            if force_newline {
                lines.push(std::mem::take(&mut cur_line));
                cur_w = 0;
            }
            continue;
        }

        let avail = (max_w - cur_w).max(1);
        let split_byte = size_string_to_width(&text, avail);
        let head_str = &text[..split_byte];
        let head_w = measure_unicode_text(1.0, head_str).round() as i32;

        // If we are mid-line and nothing fits cleanly on the remaining space without breaking a
        // single word, wrap the whole span onto the next line (`GuiUtilRenderComponents.java:53-56`).
        if cur_w > 0 && (head_w > avail || (!head_str.contains(' ') && !text.starts_with(' '))) {
            lines.push(std::mem::take(&mut cur_line));
            cur_w = 0;
            if force_newline {
                text.push('\n');
            }
            queue.push_front(BookJsonSpan {
                formatted_text: text,
                click_event: click,
                hover_event: hover,
            });
            continue;
        }

        let head = head_str.to_string();
        let tail_full = &text[split_byte..];
        let mut tail_chars = tail_full.chars();
        let consume_space = tail_chars.next() == Some(' ');
        let tail_rest = if consume_space {
            tail_chars.as_str()
        } else {
            tail_full
        };
        let carried = get_format_from_string(&head);
        let mut remainder = format!("{carried}{tail_rest}");
        if force_newline {
            remainder.push('\n');
        }

        if !head.is_empty() {
            cur_line.push(BookJsonSpan {
                formatted_text: head,
                click_event: click.clone(),
                hover_event: hover.clone(),
            });
        }
        lines.push(std::mem::take(&mut cur_line));
        cur_w = 0;

        if !tail_rest.is_empty() || force_newline {
            queue.push_front(BookJsonSpan {
                formatted_text: remainder,
                click_event: click,
                hover_event: hover,
            });
        }
    }

    lines.push(cur_line);
    lines
}

pub(super) fn parse_written_book_json_page(raw: &str) -> Option<(String, Vec<Vec<BookJsonSpan>>)> {
    let val = parse_book_json_val(raw)?;
    let mut flat = Vec::new();
    flatten_book_component(&val, BookInheritedStyle::default(), None, None, 0, &mut flat);
    let mut formatted = String::new();
    for s in &flat {
        formatted.push_str(&s.formatted_text);
    }
    let wrapped = wrap_book_json_spans(flat, BOOK_TEXT_WRAP_WIDTH);
    Some((formatted, wrapped))
}

/// Extracts a string value for `key` from relaxed SNBT or JSON compound syntax
/// (e.g. `{name:"Herobrine",type:"Zombie",id:"1234"}` or `{"name":"Herobrine"}`).
fn extract_snbt_string_field(snbt: &str, key: &str) -> Option<String> {
    let bytes = snbt.as_bytes();
    let key_bytes = key.as_bytes();
    let mut i = 0usize;
    let mut in_quote = false;
    let mut escape = false;

    while i < bytes.len() {
        let b = bytes[i];
        if in_quote {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_quote = false;
            }
            i += 1;
            continue;
        }
        if b == b'"' {
            // Check quoted key `"key":`
            if bytes.get(i + 1..i + 1 + key_bytes.len()) == Some(key_bytes)
                && bytes.get(i + 1 + key_bytes.len()) == Some(&b'"')
            {
                let mut j = i + 2 + key_bytes.len();
                while matches!(bytes.get(j), Some(b' ' | b'\t' | b'\r' | b'\n')) {
                    j += 1;
                }
                if bytes.get(j) == Some(&b':') {
                    return parse_snbt_value_after_colon(snbt, j + 1);
                }
            }
            in_quote = true;
            i += 1;
            continue;
        }
        // Check unquoted key `key:` preceded by `{`, `,`, or whitespace
        let prev_ok = i == 0
            || matches!(
                bytes[i - 1],
                b'{' | b',' | b' ' | b'\t' | b'\r' | b'\n'
            );
        if prev_ok && bytes.get(i..i + key_bytes.len()) == Some(key_bytes) {
            let mut j = i + key_bytes.len();
            while matches!(bytes.get(j), Some(b' ' | b'\t' | b'\r' | b'\n')) {
                j += 1;
            }
            if bytes.get(j) == Some(&b':') {
                return parse_snbt_value_after_colon(snbt, j + 1);
            }
        }
        i += 1;
    }
    None
}

fn parse_snbt_value_after_colon(snbt: &str, start: usize) -> Option<String> {
    let mut cur = JsonCursor::new(&snbt[start..]);
    cur.skip_ws();
    if cur.peek() == Some(b'"') {
        return cur.parse_string();
    }
    let rest = &snbt[start + cur.pos..];
    let end = rest
        .find([',', '}', ']'])
        .unwrap_or(rest.len());
    let val = rest[..end].trim();
    if val.is_empty() {
        None
    } else {
        Some(val.to_owned())
    }
}

fn extract_snbt_lore_list(snbt: &str) -> Vec<String> {
    let Some(lore_idx) = snbt.find("Lore:").or_else(|| snbt.find("\"Lore\":")) else {
        return Vec::new();
    };
    let rest = &snbt[lore_idx..];
    let Some(open) = rest.find('[') else {
        return Vec::new();
    };
    let mut cur = JsonCursor::new(&rest[open..]);
    if let Some(BookJsonVal::Array(items)) = cur.parse_value(0) {
        return items
            .into_iter()
            .filter_map(|v| v.as_string_or_number())
            .collect();
    }
    Vec::new()
}

pub(super) fn format_show_item_tooltip(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return vec!["§cInvalid Item!".to_string()];
    }
    let id = extract_snbt_string_field(trimmed, "id");
    let custom_name = extract_snbt_string_field(trimmed, "Name");
    if id.is_none() && custom_name.is_none() {
        return vec!["§cInvalid Item!".to_string()];
    }
    let mut lines = Vec::new();
    if let Some(name) = custom_name {
        lines.push(format!("§f§o{name}§r"));
    } else if let Some(item_id) = id.as_deref() {
        let short = item_id.strip_prefix("minecraft:").unwrap_or(item_id);
        let pretty: String = short
            .split('_')
            .filter(|w| !w.is_empty())
            .map(|w| {
                let mut c = w.chars();
                match c.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), c.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(format!("§f{pretty}§r"));
    }
    for lore in extract_snbt_lore_list(trimmed) {
        lines.push(format!("§5§o{lore}"));
    }
    lines
}

pub(super) fn format_show_entity_tooltip(raw: &str) -> Vec<String> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with('{') && trimmed.ends_with('}')) {
        return vec!["§cInvalid Entity!".to_string()];
    }
    let name = extract_snbt_string_field(trimmed, "name");
    let ent_type = extract_snbt_string_field(trimmed, "type");
    let id = extract_snbt_string_field(trimmed, "id");
    if name.is_none() && ent_type.is_none() && id.is_none() {
        return vec!["§cInvalid Entity!".to_string()];
    }
    let mut lines = Vec::new();
    lines.push(name.unwrap_or_default());
    if let Some(ty) = ent_type {
        lines.push(format!("Type: {ty}"));
    }
    lines.push(id.unwrap_or_default());
    lines
}

pub(super) fn format_show_achievement_tooltip(stat_id: &str) -> Vec<String> {
    let id = stat_id.trim();
    if id.is_empty() {
        return vec!["§cInvalid statistic/achievement!".to_string()];
    }
    let is_achievement = id.starts_with("achievement.");
    let (title, desc) = match id {
        "achievement.openInventory" => ("Taking Inventory", Some("Press 'E' to open your inventory.")),
        "achievement.mineWood" => ("Getting Wood", Some("Attack a tree until a block of wood pops out")),
        "achievement.buildWorkBench" => ("Benchmarking", Some("Craft a workbench with four blocks of planks")),
        "achievement.killEnemy" => ("Monster Hunter", Some("Attack and destroy a monster")),
        "achievement.diamonds" => ("DIAMONDS!", Some("Acquire diamonds with your iron tools")),
        "achievement.theEnd" => ("The End?", Some("Locate the End")),
        "achievement.theEnd2" => ("The End.", Some("Defeat the Ender Dragon")),
        _ => {
            let short = id
                .strip_prefix("achievement.")
                .or_else(|| id.strip_prefix("stat."))
                .unwrap_or(id);
            (short, None)
        }
    };
    let mut lines = vec![
        title.to_string(),
        if is_achievement {
            "§oAchievement".to_string()
        } else {
            "§oStatistic".to_string()
        },
    ];
    if let Some(d) = desc {
        lines.extend(wrap_book_text(d, 150));
    }
    lines
}
