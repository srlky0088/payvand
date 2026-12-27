//! Minimal JSON value model, parser, and serializer for the metadata
//! store. Supports objects, arrays, strings, booleans, null, and integer
//! numbers — exactly what the store emits. This is data serialization,
//! not cryptography, and must never be used to parse untrusted input
//! beyond the size-capped local metadata file.

#[derive(Debug, Clone, PartialEq)]
pub enum JsonValue {
    Null,
    Bool(bool),
    Number(i64),
    Str(String),
    Array(Vec<JsonValue>),
    /// Insertion-ordered pairs; serialization preserves order.
    Object(Vec<(String, JsonValue)>),
}

impl JsonValue {
    #[must_use]
    pub fn get(&self, key: &str) -> Option<&JsonValue> {
        match self {
            Self::Object(pairs) => pairs.iter().find(|(name, _)| name == key).map(|(_, v)| v),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(text) => Some(text),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_array(&self) -> Option<&Vec<JsonValue>> {
        match self {
            Self::Array(items) => Some(items),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Self::Number(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    /// Serialize to a compact JSON string.
    pub fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut String) {
        match self {
            Self::Null => out.push_str("null"),
            Self::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Self::Number(value) => out.push_str(&value.to_string()),
            Self::Str(text) => {
                out.push('"');
                out.push_str(&payvand_evidence::escape_json(text));
                out.push('"');
            }
            Self::Array(items) => {
                out.push('[');
                for (index, item) in items.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    item.write(out);
                }
                out.push(']');
            }
            Self::Object(pairs) => {
                out.push('{');
                for (index, (key, value)) in pairs.iter().enumerate() {
                    if index > 0 {
                        out.push(',');
                    }
                    out.push('"');
                    out.push_str(&payvand_evidence::escape_json(key));
                    out.push_str("\":");
                    value.write(out);
                }
                out.push('}');
            }
        }
    }
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let ch = self.peek()?;
        self.pos += 1;
        Some(ch)
    }

    fn skip_ws(&mut self) {
        while matches!(self.peek(), Some(' ' | '\t' | '\n' | '\r')) {
            self.pos += 1;
        }
    }

    fn expect(&mut self, expected: char) -> Option<()> {
        if self.bump() == Some(expected) {
            Some(())
        } else {
            None
        }
    }

    fn parse_value(&mut self, depth: usize) -> Option<JsonValue> {
        // The metadata file is local and size-capped, but a corrupt
        // or hostile file must not reach unbounded recursion.
        if depth > MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            '{' => self.parse_object(depth),
            '[' => self.parse_array(depth),
            '"' => self.parse_string().map(JsonValue::Str),
            't' => self.parse_literal("true", JsonValue::Bool(true)),
            'f' => self.parse_literal("false", JsonValue::Bool(false)),
            'n' => self.parse_literal("null", JsonValue::Null),
            '-' | '0'..='9' => self.parse_number(),
            _ => None,
        }
    }

    fn parse_literal(&mut self, literal: &str, value: JsonValue) -> Option<JsonValue> {
        for expected in literal.chars() {
            if self.bump()? != expected {
                return None;
            }
        }
        Some(value)
    }

    fn parse_object(&mut self, depth: usize) -> Option<JsonValue> {
        self.expect('{')?;
        let mut pairs = Vec::new();
        self.skip_ws();
        if self.peek() == Some('}') {
            self.pos += 1;
            return Some(JsonValue::Object(pairs));
        }
        loop {
            self.skip_ws();
            let key = self.parse_string()?;
            self.skip_ws();
            self.expect(':')?;
            let value = self.parse_value(depth + 1)?;
            pairs.push((key, value));
            self.skip_ws();
            match self.bump()? {
                ',' => {}
                '}' => break,
                _ => return None,
            }
        }
        Some(JsonValue::Object(pairs))
    }

    fn parse_array(&mut self, depth: usize) -> Option<JsonValue> {
        self.expect('[')?;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(']') {
            self.pos += 1;
            return Some(JsonValue::Array(items));
        }
        loop {
            items.push(self.parse_value(depth + 1)?);
            self.skip_ws();
            match self.bump()? {
                ',' => {}
                ']' => break,
                _ => return None,
            }
        }
        Some(JsonValue::Array(items))
    }

    fn parse_string(&mut self) -> Option<String> {
        self.expect('"')?;
        let mut out = String::new();
        loop {
            let ch = self.bump()?;
            match ch {
                '"' => break,
                '\\' => match self.bump()? {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    '/' => out.push('/'),
                    'n' => out.push('\n'),
                    'r' => out.push('\r'),
                    't' => out.push('\t'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..0xDC00).contains(&code) {
                            // High surrogate: a `\uDC00`-`\uDFFF`
                            // escape must follow (`char::from_u32`
                            // rejects surrogates outright).
                            if self.bump() != Some('\\') || self.bump() != Some('u') {
                                return None;
                            }
                            let low = self.parse_hex4()?;
                            if !(0xDC00..0xE000).contains(&low) {
                                return None;
                            }
                            let combined = 0x1_0000 + ((code - 0xD800) << 10) + (low - 0xDC00);
                            out.push(char::from_u32(combined)?);
                        } else if (0xDC00..0xE000).contains(&code) {
                            // Lone low surrogate.
                            return None;
                        } else {
                            out.push(char::from_u32(code)?);
                        }
                    }
                    _ => return None,
                },
                // Unescaped control characters are invalid JSON.
                '\u{0}'..='\u{1f}' => return None,
                other => out.push(other),
            }
        }
        Some(out)
    }

    fn parse_hex4(&mut self) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..4 {
            let digit = self.bump()?.to_digit(16)?;
            value = (value << 4) | digit;
        }
        Some(value)
    }

    fn parse_number(&mut self) -> Option<JsonValue> {
        let start = self.pos;
        if self.peek() == Some('-') {
            self.pos += 1;
        }
        match self.peek()? {
            '0' => {
                self.pos += 1;
            }
            '1'..='9' => {
                while matches!(self.peek(), Some('0'..='9')) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        // Leading zeros, fractional, and exponent numbers are
        // outside the store's shape.
        if matches!(self.peek(), Some('0'..='9' | '.' | 'e' | 'E')) {
            return None;
        }
        let text: String = self.chars[start..self.pos].iter().collect();
        text.parse::<i64>().ok().map(JsonValue::Number)
    }
}

/// Maximum container nesting accepted by the parser. Real store
/// files nest only a few levels; this bound keeps a corrupt or
/// hostile file from exhausting the stack via recursion.
const MAX_JSON_DEPTH: usize = 128;

/// Parse a complete JSON text. Trailing garbage is an error.
#[must_use]
pub fn parse(text: &str) -> Option<JsonValue> {
    let mut parser = Parser {
        chars: text.chars().collect(),
        pos: 0,
    };
    let value = parser.parse_value(0)?;
    parser.skip_ws();
    if parser.pos == parser.chars.len() {
        Some(value)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_nested_values() {
        let value = JsonValue::Object(vec![
            ("name".to_owned(), JsonValue::Str("علی «رضایی»".to_owned())),
            ("n".to_owned(), JsonValue::Number(-42)),
            ("ok".to_owned(), JsonValue::Bool(true)),
            ("nothing".to_owned(), JsonValue::Null),
            (
                "items".to_owned(),
                JsonValue::Array(vec![JsonValue::Number(1), JsonValue::Number(2)]),
            ),
        ]);
        let text = value.to_json_string();
        assert_eq!(parse(&text), Some(value));
    }

    #[test]
    fn rejects_garbage_and_floats() {
        assert_eq!(parse("{not json"), None);
        assert_eq!(parse("{\"a\":1.5}"), None);
        assert_eq!(parse("[1,2] trailing"), None);
    }

    #[test]
    fn unicode_escape_parses() {
        assert_eq!(
            parse("\"\\u0644\\u06cc\""),
            Some(JsonValue::Str("لی".to_owned()))
        );
    }

    #[test]
    fn surrogate_pairs_combine_and_lone_surrogates_reject() {
        // U+1F600 encoded as a UTF-16 surrogate pair.
        assert_eq!(
            parse("\"\\uD83D\\uDE00\""),
            Some(JsonValue::Str("😀".to_owned()))
        );
        assert_eq!(parse("\"\\uD83D\""), None);
        assert_eq!(parse("\"\\uD83D\\u0041\""), None);
        assert_eq!(parse("\"\\uDE00\""), None);
    }

    #[test]
    fn strictness_rejects_controls_leading_zeros_and_deep_nesting() {
        // Raw control character inside a string.
        assert_eq!(parse("\"a\u{1}b\""), None);
        // Leading-zero number.
        assert_eq!(parse("[01]"), None);
        assert_eq!(
            parse("[-0]"),
            Some(JsonValue::Array(vec![JsonValue::Number(0)]))
        );
        // Deep nesting is rejected instead of recursing unboundedly.
        let deep = format!("{}0{}", "[".repeat(300), "]".repeat(300));
        assert_eq!(parse(&deep), None);
        // Reasonable nesting still parses.
        let shallow = format!("{}0{}", "[".repeat(20), "]".repeat(20));
        assert!(parse(&shallow).is_some());
    }
}
