//! Ordered JSON that keeps number text, written like Gson's `setPrettyPrinting()` (`JsonUtils.GSON`),
//! so a MaLiLib config file saves back byte for byte.

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Json::Obj(o) => o.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// `JsonObject.add`: replaces in place, else appends.
    pub fn set(&mut self, key: &str, value: Json) {
        if !matches!(self, Json::Obj(_)) {
            *self = Json::Obj(Vec::new());
        }
        if let Json::Obj(o) = self {
            match o.iter_mut().find(|(k, _)| k == key) {
                Some(e) => e.1 = value,
                None => o.push((key.to_string(), value)),
            }
        }
    }

    /// The member `key` as an object, made if missing.
    pub fn child(&mut self, key: &str) -> &mut Json {
        if self.get(key).is_none() {
            self.set(key, Json::Obj(Vec::new()));
        }
        match self {
            Json::Obj(o) => &mut o.iter_mut().find(|(k, _)| k == key).unwrap().1,
            _ => unreachable!(),
        }
    }

    pub fn parse(text: &str) -> Option<Json> {
        let mut p = Parser { s: text.as_bytes(), i: 0 };
        p.value(0)
    }

    pub fn write(&self) -> String {
        let mut out = String::new();
        self.write_into(&mut out, 0);
        out
    }

    fn write_into(&self, out: &mut String, depth: usize) {
        let pad = |out: &mut String, n: usize| (0..n).for_each(|_| out.push_str("  "));
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) => out.push_str(n),
            Json::Str(s) => write_str(out, s),
            Json::Arr(a) if a.is_empty() => out.push_str("[]"),
            Json::Obj(o) if o.is_empty() => out.push_str("{}"),
            Json::Arr(a) => {
                out.push('[');
                for (i, v) in a.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    pad(out, depth + 1);
                    v.write_into(out, depth + 1);
                }
                out.push('\n');
                pad(out, depth);
                out.push(']');
            }
            Json::Obj(o) => {
                out.push('{');
                for (i, (k, v)) in o.iter().enumerate() {
                    out.push_str(if i == 0 { "\n" } else { ",\n" });
                    pad(out, depth + 1);
                    write_str(out, k);
                    out.push_str(": ");
                    v.write_into(out, depth + 1);
                }
                out.push('\n');
                pad(out, depth);
                out.push('}');
            }
        }
    }
}

/// Gson's string escaping with HTML escaping on (the default).
fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{c}' => out.push_str("\\f"),
            '<' | '>' | '&' | '=' | '\'' | '\u{2028}' | '\u{2029}' => out.push_str(&format!("\\u{:04x}", c as u32)),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.s.get(self.i).is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        let hit = self.s.get(self.i) == Some(&c);
        self.i += hit as usize;
        hit
    }

    fn value(&mut self, depth: u32) -> Option<Json> {
        if depth > 64 {
            return None;
        }
        self.ws();
        Some(match *self.s.get(self.i)? {
            b'{' => {
                self.i += 1;
                let mut o = Vec::new();
                while !self.eat(b'}') {
                    let Json::Str(k) = self.value(depth + 1)? else { return None };
                    if !self.eat(b':') {
                        return None;
                    }
                    o.push((k, self.value(depth + 1)?));
                    self.eat(b',');
                }
                Json::Obj(o)
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                while !self.eat(b']') {
                    a.push(self.value(depth + 1)?);
                    self.eat(b',');
                }
                Json::Arr(a)
            }
            b'"' => Json::Str(self.string()?),
            _ => {
                let start = self.i;
                while self.s.get(self.i).is_some_and(|c| !c.is_ascii_whitespace() && !b",]}:".contains(c)) {
                    self.i += 1;
                }
                match std::str::from_utf8(&self.s[start..self.i]).ok()? {
                    "" => return None,
                    "true" => Json::Bool(true),
                    "false" => Json::Bool(false),
                    "null" => Json::Null,
                    n => Json::Num(n.to_string()),
                }
            }
        })
    }

    fn string(&mut self) -> Option<String> {
        self.i += 1;
        let mut out = Vec::new();
        let mut units: Vec<u16> = Vec::new();
        loop {
            let c = *self.s.get(self.i)?;
            self.i += 1;
            if c == b'\\' && self.s.get(self.i) == Some(&b'u') {
                let hex = std::str::from_utf8(self.s.get(self.i + 1..self.i + 5)?).ok()?;
                units.push(u16::from_str_radix(hex, 16).ok()?);
                self.i += 5;
                continue;
            }
            if !units.is_empty() {
                out.extend_from_slice(String::from_utf16_lossy(&units).as_bytes());
                units.clear();
            }
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = *self.s.get(self.i)?;
                    self.i += 1;
                    out.push(match e {
                        b'n' => b'\n',
                        b't' => b'\t',
                        b'r' => b'\r',
                        b'b' => 8,
                        b'f' => 12,
                        other => other,
                    });
                }
                c => out.push(c),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Json;

    #[test]
    fn written_text_reads_back_the_same() {
        let text = Json::parse(r#"{"Generic": {"a": 1, "b": 0.5, "c": "x\"y\\z"}, "list": [true, null, "k"], "empty": {}}"#).unwrap().write();
        assert_eq!(Json::parse(&text).unwrap().write(), text);
    }
}
