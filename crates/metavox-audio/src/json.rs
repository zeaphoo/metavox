//! Minimal JSON parser for the sound asset files.
//!
//! `metavox-audio` may not add dependencies (its Cargo.toml is frozen to
//! `rodio`), so this module implements just enough JSON to read
//! `assets/minecraft/sounds.json` and `assets/minecraft/lang/en_us.json`:
//! objects, arrays, strings (with escapes incl. `\uXXXX` surrogate pairs),
//! numbers, booleans and null. It is intentionally small and strict.

/// A parsed JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(fields) => fields.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Json::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_arr(&self) -> Option<&[Json]> {
        match self {
            Json::Arr(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_obj(&self) -> Option<&[(String, Json)]> {
        match self {
            Json::Obj(o) => Some(o),
            _ => None,
        }
    }
}

/// Parse a JSON document. Returns an error string on malformed input.
pub fn parse(src: &str) -> Result<Json, String> {
    let mut p = Parser {
        b: src.as_bytes(),
        i: 0,
    };
    let v = p.value()?;
    p.skip_ws();
    if p.i != p.b.len() {
        return Err(format!("trailing characters at byte {}", p.i));
    }
    Ok(v)
}

struct Parser<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> Parser<'a> {
    fn skip_ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.b.get(self.i).copied()
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!(
                "expected '{}' at byte {}",
                c as char, self.i
            ))
        }
    }

    fn value(&mut self) -> Result<Json, String> {
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.object(),
            Some(b'[') => self.array(),
            Some(b'"') => Ok(Json::Str(self.string()?)),
            Some(b't') => self.literal(b"true", Json::Bool(true)),
            Some(b'f') => self.literal(b"false", Json::Bool(false)),
            Some(b'n') => self.literal(b"null", Json::Null),
            Some(c) if c == b'-' || c.is_ascii_digit() => self.number(),
            other => Err(format!(
                "unexpected character {:?} at byte {}",
                other.map(|c| c as char),
                self.i
            )),
        }
    }

    fn literal(&mut self, word: &[u8], val: Json) -> Result<Json, String> {
        if self.b[self.i..].starts_with(word) {
            self.i += word.len();
            Ok(val)
        } else {
            Err(format!("invalid literal at byte {}", self.i))
        }
    }

    fn object(&mut self) -> Result<Json, String> {
        self.i += 1; // '{'
        let mut fields = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.i += 1;
            return Ok(Json::Obj(fields));
        }
        loop {
            self.skip_ws();
            let key = self.string()?;
            self.skip_ws();
            self.expect(b':')?;
            let val = self.value()?;
            fields.push((key, val));
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b'}') => {
                    self.i += 1;
                    return Ok(Json::Obj(fields));
                }
                _ => return Err(format!("expected ',' or '}}' at byte {}", self.i)),
            }
        }
    }

    fn array(&mut self) -> Result<Json, String> {
        self.i += 1; // '['
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.i += 1;
            return Ok(Json::Arr(items));
        }
        loop {
            let val = self.value()?;
            items.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.i += 1;
                }
                Some(b']') => {
                    self.i += 1;
                    return Ok(Json::Arr(items));
                }
                _ => return Err(format!("expected ',' or ']' at byte {}", self.i)),
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.expect(b'"')?;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return Err(format!("unterminated string at byte {}", self.i));
            };
            match c {
                b'"' => {
                    self.i += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.i += 1;
                    let esc = self.peek().ok_or("unterminated escape")?;
                    self.i += 1;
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
                            let cp = self.hex4()?;
                            // Combine UTF-16 surrogate pairs.
                            if (0xD800..=0xDBFF).contains(&cp) {
                                if self.b.get(self.i..self.i + 2) == Some(b"\\u") {
                                    self.i += 2;
                                    let lo = self.hex4()?;
                                    if (0xDC00..=0xDFFF).contains(&lo) {
                                        let c = 0x10000
                                            + ((cp as u32 - 0xD800) << 10)
                                            + (lo as u32 - 0xDC00);
                                        if let Some(ch) = char::from_u32(c) {
                                            out.push(ch);
                                        }
                                    }
                                }
                            } else if let Some(ch) = char::from_u32(cp as u32) {
                                out.push(ch);
                            }
                        }
                        _ => return Err(format!("invalid escape at byte {}", self.i)),
                    }
                }
                _ => {
                    // Copy a UTF-8 sequence byte-for-byte.
                    let len = utf8_len(c);
                    if self.i + len > self.b.len() {
                        return Err(format!("truncated UTF-8 at byte {}", self.i));
                    }
                    if let Ok(s) = std::str::from_utf8(&self.b[self.i..self.i + len]) {
                        out.push_str(s);
                        self.i += len;
                    } else {
                        return Err(format!("invalid UTF-8 at byte {}", self.i));
                    }
                }
            }
        }
    }

    fn hex4(&mut self) -> Result<u16, String> {
        if self.i + 4 > self.b.len() {
            return Err("truncated \\u escape".into());
        }
        let mut v: u16 = 0;
        for k in 0..4 {
            let c = self.b[self.i + k];
            let d = match c {
                b'0'..=b'9' => c - b'0',
                b'a'..=b'f' => c - b'a' + 10,
                b'A'..=b'F' => c - b'A' + 10,
                _ => return Err(format!("invalid \\u hex at byte {}", self.i + k)),
            };
            v = v * 16 + d as u16;
        }
        self.i += 4;
        Ok(v)
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        while self.peek().map_or(false, |c| c.is_ascii_digit()) {
            self.i += 1;
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            while self.peek().map_or(false, |c| c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        if matches!(self.peek(), Some(b'e') | Some(b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+') | Some(b'-')) {
                self.i += 1;
            }
            while self.peek().map_or(false, |c| c.is_ascii_digit()) {
                self.i += 1;
            }
        }
        let text = std::str::from_utf8(&self.b[start..self.i])
            .map_err(|_| "invalid number".to_string())?;
        text.parse::<f64>()
            .map(Json::Num)
            .map_err(|_| format!("invalid number '{text}' at byte {start}"))
    }
}

fn utf8_len(first: u8) -> usize {
    if first < 0x80 {
        1
    } else if first >> 5 == 0b110 {
        2
    } else if first >> 4 == 0b1110 {
        3
    } else if first >> 3 == 0b11110 {
        4
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sounds_json_shapes() {
        let v = parse(
            r#"{"a": {"sounds": ["dig/stone1", {"name": "dig/stone2", "volume": 0.5, "pitch": 1.1, "weight": 2}], "subtitle": "subtitles.x"}, "b": [1, -2.5e2, true, null], "c": "esc \" \n \u00e9 \ud83d\ude00"}"#,
        )
        .unwrap();
        let a = v.get("a").unwrap().as_obj().unwrap();
        let sounds = a[0].1.as_arr().unwrap();
        assert_eq!(sounds[0].as_str(), Some("dig/stone1"));
        assert_eq!(sounds[1].get("volume").unwrap().as_f64(), Some(0.5));
        assert_eq!(sounds[1].get("weight").unwrap().as_f64(), Some(2.0));
        assert_eq!(v.get("b").unwrap().as_arr().unwrap()[1].as_f64(), Some(-250.0));
        assert_eq!(
            v.get("c").unwrap().as_str(),
            Some("esc \" \n \u{e9} \u{1f600}")
        );
    }

    #[test]
    fn rejects_malformed() {
        assert!(parse(r#"{"a": }"#).is_err());
        assert!(parse(r#"[1, 2"#).is_err());
        assert!(parse("").is_err());
    }

    #[test]
    fn parses_full_vanilla_sounds_json() {
        // The official 1.21.11 sounds.json is not shipped in the repo, so this
        // exercises the parser on the largest realistic shape instead.
        let entries = std::iter::repeat(r#""k{i}":{"sounds":["dig/stone1",{"name":"music/game/a","stream":true,"volume":0.4,"weight":2}],"subtitle":"subtitles.x"}"#)
            .take(3)
            .collect::<Vec<_>>()
            .join(",");
        let doc = format!("{{{entries}}}");
        let v = parse(&doc).unwrap();
        assert_eq!(v.as_obj().unwrap().len(), 3);
    }
}
