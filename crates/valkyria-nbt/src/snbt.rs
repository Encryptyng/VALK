//! Canonical vanilla 1.8.9 Mojangson / SNBT parser (`JsonToNBT.java`) and NBT query helpers
//! shared across `valkyria-server`, `valkyria-muninn`, and `valkyria-chat`.

use crate::nbt::{NbtCompound, NbtTag};

/// Recursive vanilla 1.8.9 Mojangson / SNBT parser (`JsonToNBT.java`) supporting nested
/// compounds `{...}`, lists `[...]` (including 1.8.9 indexed `[0:...]`), typed arrays
/// `[B;...]` / `[I;...]`, quoted & unquoted keys/strings, escape sequences, booleans
/// (`true`/`false`), and typed numeric suffixes (`b/s/l/f/d`).
struct SnbtParser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> SnbtParser<'a> {
    const MAX_DEPTH: usize = 64;

    fn new(input: &'a str) -> Self {
        Self { input, pos: 0 }
    }

    #[inline]
    fn rest(&self) -> &'a str {
        &self.input[self.pos..]
    }

    #[inline]
    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    #[inline]
    fn next_char(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += ch.len_utf8();
        Some(ch)
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.peek() {
            if ch.is_ascii_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }

    fn parse_compound(&mut self, depth: usize) -> Result<NbtCompound, String> {
        if depth > Self::MAX_DEPTH {
            return Err("SNBT nesting depth exceeded".to_string());
        }
        self.skip_ws();
        if self.next_char() != Some('{') {
            return Err(format!("Expected '{{' at byte {}", self.pos));
        }
        let mut out = NbtCompound::new();
        loop {
            self.skip_ws();
            if self.peek() == Some('}') {
                self.next_char();
                return Ok(out);
            }
            let key = self.parse_key()?;
            self.skip_ws();
            if self.next_char() != Some(':') {
                return Err(format!("Expected ':' after key '{key}' at byte {}", self.pos));
            }
            let val = self.parse_value(depth + 1)?;
            out.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.next_char();
                }
                Some('}') => {
                    self.next_char();
                    return Ok(out);
                }
                other => {
                    return Err(format!(
                        "Expected ',' or '}}' in compound, got {other:?} at byte {}",
                        self.pos
                    ));
                }
            }
        }
    }

    fn parse_key(&mut self) -> Result<String, String> {
        self.skip_ws();
        match self.peek() {
            Some('"' | '\'') => self.parse_quoted_string(),
            Some(_) => {
                let start = self.pos;
                while let Some(ch) = self.peek() {
                    if matches!(ch, ':' | ',' | '}' | ']' | '{' | '[') || ch.is_ascii_whitespace() {
                        break;
                    }
                    self.pos += ch.len_utf8();
                }
                let raw = &self.input[start..self.pos];
                if raw.is_empty() {
                    Err(format!("Expected compound key at byte {}", self.pos))
                } else {
                    Ok(raw.to_string())
                }
            }
            None => Err("Unexpected end of SNBT while reading key".to_string()),
        }
    }

    fn parse_quoted_string(&mut self) -> Result<String, String> {
        let quote = self
            .next_char()
            .ok_or_else(|| "Unexpected end of SNBT while reading quoted string".to_string())?;
        let mut out = String::new();
        while let Some(ch) = self.next_char() {
            if ch == '\\' {
                let esc = self
                    .next_char()
                    .ok_or_else(|| "Unterminated escape in SNBT string".to_string())?;
                match esc {
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'u' => {
                        let mut hex = String::with_capacity(4);
                        for _ in 0..4 {
                            if let Some(h) = self.next_char() {
                                hex.push(h);
                            }
                        }
                        if let Ok(code) = u32::from_str_radix(&hex, 16)
                            && let Some(u) = char::from_u32(code)
                        {
                            out.push(u);
                        }
                    }
                    other => out.push(other),
                }
            } else if ch == quote {
                return Ok(out);
            } else {
                out.push(ch);
            }
        }
        Err("Unterminated quoted string in SNBT".to_string())
    }

    fn parse_list_or_array(&mut self, depth: usize) -> Result<NbtTag, String> {
        if depth > Self::MAX_DEPTH {
            return Err("SNBT nesting depth exceeded".to_string());
        }
        self.skip_ws();
        if self.next_char() != Some('[') {
            return Err(format!("Expected '[' at byte {}", self.pos));
        }
        self.skip_ws();
        if self.rest().len() >= 2 {
            let bytes = self.rest().as_bytes();
            if bytes[1] == b';' && matches!(bytes[0], b'B' | b'b' | b'I' | b'i') {
                let kind = bytes[0].to_ascii_uppercase();
                self.pos += 2;
                return if kind == b'B' {
                    self.parse_byte_array_body()
                } else {
                    self.parse_int_array_body()
                };
            }
        }
        let mut items = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                self.next_char();
                return Ok(NbtTag::List(items));
            }
            // Vanilla 1.8.9 Mojangson allows optional `<index>:` prefix inside lists (e.g. `[0:{...}]`).
            let save = self.pos;
            let mut saw_digit = false;
            while let Some(ch) = self.peek() {
                if ch.is_ascii_digit() {
                    saw_digit = true;
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if saw_digit && self.peek() == Some(':') {
                self.pos += 1;
            } else {
                self.pos = save;
            }

            let val = self.parse_value(depth + 1)?;
            items.push(val);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.next_char();
                }
                Some(']') => {
                    self.next_char();
                    return Ok(NbtTag::List(items));
                }
                other => {
                    return Err(format!(
                        "Expected ',' or ']' in list, got {other:?} at byte {}",
                        self.pos
                    ));
                }
            }
        }
    }

    fn parse_byte_array_body(&mut self) -> Result<NbtTag, String> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                self.next_char();
                return Ok(NbtTag::ByteArray(out));
            }
            let tok = self.read_unquoted_token();
            let trimmed = tok
                .strip_suffix('b')
                .or_else(|| tok.strip_suffix('B'))
                .unwrap_or(tok);
            let v = trimmed
                .parse::<i8>()
                .map_err(|_| format!("Invalid byte array element '{tok}'"))?;
            out.push(v);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.next_char();
                }
                Some(']') => {
                    self.next_char();
                    return Ok(NbtTag::ByteArray(out));
                }
                other => {
                    return Err(format!(
                        "Expected ',' or ']' in byte array, got {other:?} at byte {}",
                        self.pos
                    ));
                }
            }
        }
    }

    fn parse_int_array_body(&mut self) -> Result<NbtTag, String> {
        let mut out = Vec::new();
        loop {
            self.skip_ws();
            if self.peek() == Some(']') {
                self.next_char();
                return Ok(NbtTag::IntArray(out));
            }
            let tok = self.read_unquoted_token();
            let v = tok
                .parse::<i32>()
                .map_err(|_| format!("Invalid int array element '{tok}'"))?;
            out.push(v);
            self.skip_ws();
            match self.peek() {
                Some(',') => {
                    self.next_char();
                }
                Some(']') => {
                    self.next_char();
                    return Ok(NbtTag::IntArray(out));
                }
                other => {
                    return Err(format!(
                        "Expected ',' or ']' in int array, got {other:?} at byte {}",
                        self.pos
                    ));
                }
            }
        }
    }

    fn read_unquoted_token(&mut self) -> &'a str {
        let start = self.pos;
        while let Some(ch) = self.peek() {
            if matches!(ch, ',' | '}' | ']') {
                break;
            }
            self.pos += ch.len_utf8();
        }
        self.input[start..self.pos].trim()
    }

    fn parse_value(&mut self, depth: usize) -> Result<NbtTag, String> {
        self.skip_ws();
        match self.peek() {
            Some('{') => Ok(NbtTag::Compound(self.parse_compound(depth)?)),
            Some('[') => self.parse_list_or_array(depth),
            Some('"' | '\'') => Ok(NbtTag::String(self.parse_quoted_string()?)),
            Some(_) => {
                let tok = self.read_unquoted_token();
                if tok.is_empty() {
                    return Err(format!("Expected SNBT value at byte {}", self.pos));
                }
                Ok(Self::parse_primitive(tok))
            }
            None => Err("Unexpected end of SNBT while reading value".to_string()),
        }
    }

    fn parse_primitive(tok: &str) -> NbtTag {
        if tok.eq_ignore_ascii_case("true") {
            return NbtTag::Byte(1);
        }
        if tok.eq_ignore_ascii_case("false") {
            return NbtTag::Byte(0);
        }
        if tok.len() >= 2 {
            let last = tok.as_bytes()[tok.len() - 1];
            let body = &tok[..tok.len() - 1];
            match last {
                b'b' | b'B' => {
                    if let Ok(v) = body.parse::<i8>() {
                        return NbtTag::Byte(v);
                    }
                }
                b's' | b'S' => {
                    if let Ok(v) = body.parse::<i16>() {
                        return NbtTag::Short(v);
                    }
                }
                b'l' | b'L' => {
                    if let Ok(v) = body.parse::<i64>() {
                        return NbtTag::Long(v);
                    }
                }
                b'f' | b'F' => {
                    if let Ok(v) = body.parse::<f32>()
                        && v.is_finite()
                    {
                        return NbtTag::Float(v);
                    }
                }
                b'd' | b'D' => {
                    if let Ok(v) = body.parse::<f64>()
                        && v.is_finite()
                    {
                        return NbtTag::Double(v);
                    }
                }
                _ => {}
            }
        }
        if !tok.contains('.')
            && !tok.contains('e')
            && !tok.contains('E')
            && let Ok(v) = tok.parse::<i32>()
        {
            return NbtTag::Int(v);
        }
        if (tok.contains('.') || tok.contains('e') || tok.contains('E'))
            && let Ok(v) = tok.parse::<f64>()
            && v.is_finite()
        {
            return NbtTag::Double(v);
        }
        NbtTag::String(tok.to_string())
    }
}

/// Parses a full vanilla 1.8.9 Mojangson/SNBT compound (`{...}`) into an [`NbtCompound`].
pub fn parse_snbt_compound(snbt: &str) -> Result<NbtCompound, String> {
    let mut parser = SnbtParser::new(snbt);
    let compound = parser.parse_compound(0)?;
    parser.skip_ws();
    if parser.peek().is_some() {
        return Err(format!(
            "Unexpected trailing characters in SNBT at byte {}",
            parser.pos
        ));
    }
    Ok(compound)
}

/// Extracts any numeric [`NbtTag`] as `f64`.
#[inline]
pub fn nbt_tag_as_f64(tag: &NbtTag) -> Option<f64> {
    match tag {
        NbtTag::Byte(v) => Some(*v as f64),
        NbtTag::Short(v) => Some(*v as f64),
        NbtTag::Int(v) => Some(*v as f64),
        NbtTag::Long(v) => Some(*v as f64),
        NbtTag::Float(v) => Some(*v as f64),
        NbtTag::Double(v) => Some(*v),
        _ => None,
    }
}

/// Recursive vanilla `NBTUtil.func_181123_a` subset match (`want` ⊆ `actual`).
pub fn nbt_tag_matches_subset(want: &NbtTag, actual: &NbtTag, compare_list: bool) -> bool {
    match (want, actual) {
        (NbtTag::Compound(wc), NbtTag::Compound(ac)) => wc
            .iter()
            .all(|(k, wv)| ac.get(k).is_some_and(|av| nbt_tag_matches_subset(wv, av, compare_list))),
        (NbtTag::List(wl), NbtTag::List(al)) if compare_list => wl
            .iter()
            .all(|wv| al.iter().any(|av| nbt_tag_matches_subset(wv, av, true))),
        (NbtTag::List(wl), NbtTag::List(al)) => wl == al,
        _ if compare_list => match (nbt_tag_as_f64(want), nbt_tag_as_f64(actual)) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-6,
            _ => want == actual,
        },
        _ => want == actual,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snbt_parses_compounds_indexed_lists_arrays_and_suffixes() {
        let c = parse_snbt_compound(
            r#"{id:"minecraft:diamond_sword",Count:1b,Damage:0s,tag:{Unbreakable:1b,ench:[0:{id:16s,lvl:5s}],arr:[I;1,2,3],bytes:[B;1b,-2b]}}"#,
        )
        .expect("parse SNBT");
        assert_eq!(c.get_string("id"), Some("minecraft:diamond_sword"));
        assert_eq!(c.get("Count").and_then(nbt_tag_as_f64), Some(1.0));
        let tag = c.get_compound("tag").expect("tag compound");
        assert_eq!(tag.get_byte("Unbreakable"), Some(1));
        assert!(matches!(tag.get("arr"), Some(NbtTag::IntArray(v)) if v == &[1, 2, 3]));
        assert!(matches!(tag.get("bytes"), Some(NbtTag::ByteArray(v)) if v == &[1, -2]));
    }
}
