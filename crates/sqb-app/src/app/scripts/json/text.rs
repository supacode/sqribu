//! JSON as text.

use std::collections::BTreeMap;

use super::{DEEPEST, Items, Json, Many};

pub(super) fn written(json: &Json) -> Vec<u8> {
    let mut text = Vec::new();
    write(json, &mut text);
    text
}

fn write(json: &Json, text: &mut Vec<u8>) {
    match json {
        Json::Null => text.extend(b"null"),
        Json::Yes(yes) => text.extend(if *yes { b"true".as_slice() } else { b"false" }),
        // There is no word for the others.
        Json::Number(number) if number.is_finite() => text.extend(number.to_string().bytes()),
        Json::Number(_) => text.extend(b"null"),
        Json::Text(content) => write_text(content, text),
        Json::Many(many) => match &*many.items.borrow() {
            Items::List(list) => {
                text.push(b'[');
                for (place, item) in list.iter().enumerate() {
                    if place > 0 {
                        text.extend(b", ");
                    }
                    write(item, text);
                }
                text.push(b']');
            }
            Items::Object(object) => {
                text.push(b'{');
                for (place, (key, item)) in object.iter().enumerate() {
                    if place > 0 {
                        text.extend(b", ");
                    }
                    write_text(key, text);
                    text.extend(b": ");
                    write(item, text);
                }
                text.push(b'}');
            }
        },
    }
}

fn write_text(content: &[u8], text: &mut Vec<u8>) {
    text.push(b'"');
    for byte in content {
        match byte {
            b'"' | b'\\' => text.extend([b'\\', *byte]),
            b'\n' => text.extend(b"\\n"),
            b'\r' => text.extend(b"\\r"),
            b'\t' => text.extend(b"\\t"),
            0..0x20 => text.extend(format!("\\u{byte:04x}").bytes()),
            _ => text.push(*byte),
        }
    }
    text.push(b'"');
}

pub(super) fn read(text: &[u8]) -> Result<Json, String> {
    let mut reader = Reader { text, at: 0 };
    let json = reader.value(0)?;
    reader.skip();
    match reader.text.get(reader.at) {
        None => Ok(json),
        Some(_) => Err(reader.unexpected()),
    }
}

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn unexpected(&self) -> String {
        match self.text.get(self.at) {
            None => "unexpected end of JSON input".into(),
            Some(byte) => format!("unexpected '{}' in JSON at byte {}", char::from(*byte).escape_default(), self.at + 1),
        }
    }

    fn skip(&mut self) {
        while matches!(self.text.get(self.at), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.at += 1;
        }
    }

    /// Goes on past this if it comes next.
    fn takes(&mut self, next: &[u8]) -> bool {
        let is_next = self.text[self.at..].starts_with(next);
        self.at += if is_next { next.len() } else { 0 };
        is_next
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > DEEPEST {
            return Err(format!("JSON can only be {DEEPEST} levels deep."));
        }
        self.skip();
        match self.text.get(self.at) {
            Some(b'{') => self.object(depth),
            Some(b'[') => self.list(depth),
            Some(b'"') => self.string().map(Json::Text),
            Some(b'-' | b'0'..=b'9') => self.number(),
            _ if self.takes(b"true") => Ok(Json::Yes(true)),
            _ if self.takes(b"false") => Ok(Json::Yes(false)),
            _ if self.takes(b"null") => Ok(Json::Null),
            _ => Err(self.unexpected()),
        }
    }

    /// Whether another one follows, after one or at the beginning.
    fn goes_on(&mut self, is_first: bool, end: &[u8]) -> Result<bool, String> {
        self.skip();
        if self.takes(end) {
            return Ok(false);
        }
        if is_first || self.takes(b",") { Ok(true) } else { Err(self.unexpected()) }
    }

    fn list(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut list = Vec::new();
        while self.goes_on(list.is_empty(), b"]")? {
            list.push(self.value(depth + 1)?);
        }
        Ok(Json::Many(Many::new(Items::List(list), depth)))
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        self.at += 1;
        let mut object = BTreeMap::new();
        while self.goes_on(object.is_empty(), b"}")? {
            self.skip();
            if self.text.get(self.at) != Some(&b'"') {
                return Err(self.unexpected());
            }
            let key = self.string()?;
            self.skip();
            if !self.takes(b":") {
                return Err(self.unexpected());
            }
            object.insert(key, self.value(depth + 1)?);
        }
        Ok(Json::Many(Many::new(Items::Object(object), depth)))
    }

    fn number(&mut self) -> Result<Json, String> {
        let start = self.at;
        let digits = |reader: &mut Self| {
            let from = reader.at;
            while reader.text.get(reader.at).is_some_and(u8::is_ascii_digit) {
                reader.at += 1;
            }
            if reader.at > from { Ok(()) } else { Err(reader.unexpected()) }
        };
        self.takes(b"-");
        if !self.takes(b"0") {
            digits(self)?;
        }
        if self.takes(b".") {
            digits(self)?;
        }
        if self.takes(b"e") || self.takes(b"E") {
            let _ = self.takes(b"+") || self.takes(b"-");
            digits(self)?;
        }
        let number = std::str::from_utf8(&self.text[start..self.at]).ok().and_then(|text| text.parse().ok());
        number.map(Json::Number).ok_or_else(|| self.unexpected())
    }

    fn string(&mut self) -> Result<Vec<u8>, String> {
        self.at += 1;
        let mut content = Vec::new();
        loop {
            match self.text.get(self.at) {
                None | Some(0..0x20) => return Err(self.unexpected()),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(content);
                }
                Some(b'\\') => {
                    self.at += 1;
                    self.escaped(&mut content)?;
                }
                Some(byte) => {
                    content.push(*byte);
                    self.at += 1;
                }
            }
        }
    }

    fn escaped(&mut self, content: &mut Vec<u8>) -> Result<(), String> {
        let sign = match self.text.get(self.at) {
            Some(sign @ (b'"' | b'\\' | b'/')) => *sign,
            Some(b'b') => 8,
            Some(b'f') => 12,
            Some(b'n') => b'\n',
            Some(b'r') => b'\r',
            Some(b't') => b'\t',
            Some(b'u') => {
                self.at += 1;
                let mut code = self.unit()?;
                // Signs from further up come in two halves.
                if (0xD800..0xDC00).contains(&code) && self.text[self.at..].starts_with(b"\\u") {
                    let before = self.at;
                    self.at += 2;
                    let second = self.unit()?;
                    if (0xDC00..0xE000).contains(&second) {
                        code = 0x10000 + ((code - 0xD800) << 10) + (second - 0xDC00);
                    } else {
                        self.at = before;
                    }
                }
                let sign = char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER);
                content.extend(sign.encode_utf8(&mut [0; 4]).bytes());
                return Ok(());
            }
            _ => return Err(self.unexpected()),
        };
        content.push(sign);
        self.at += 1;
        Ok(())
    }

    /// Four hexadecimal digits.
    fn unit(&mut self) -> Result<u32, String> {
        let mut code = 0;
        for _ in 0..4 {
            let digit = self.text.get(self.at).and_then(|byte| char::from(*byte).to_digit(16));
            code = code * 16 + digit.ok_or_else(|| self.unexpected())?;
            self.at += 1;
        }
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_come_back_as_they_were() {
        for text in ["null", "true", "-0.5", "[]", "{}", "\"\\\"\\\\\\n\\u0001ä\"", "[1, [2, {\"a\": []}], \"\"]"] {
            assert_eq!(String::from_utf8(written(&read(text.as_bytes()).unwrap())).unwrap(), text);
        }
        assert_eq!(read(br#""\ud83d\ude00\ud83dx\u0041\/""#), Ok(Json::Text("😀\u{fffd}xA/".into())));
        assert_eq!(read(b" [ 1 , 2e1 ] \n").map(|json| written(&json)), Ok(b"[1, 20]".to_vec()));
    }

    #[test]
    fn what_is_wrong_is_said() {
        for (text, problem) in [
            ("", "unexpected end of JSON input"),
            ("[1", "unexpected end of JSON input"),
            ("[1,]", "unexpected ']' in JSON at byte 4"),
            ("[1 2]", "unexpected '2' in JSON at byte 4"),
            ("{a:1}", "unexpected 'a' in JSON at byte 2"),
            ("01", "unexpected '1' in JSON at byte 2"),
            ("1 x", "unexpected 'x' in JSON at byte 3"),
            ("\"\n\"", "unexpected '\\n' in JSON at byte 2"),
            ("\"\\x\"", "unexpected 'x' in JSON at byte 3"),
            ("nul", "unexpected 'n' in JSON at byte 1"),
            ("-", "unexpected end of JSON input"),
        ] {
            assert_eq!(read(text.as_bytes()), Err(problem.to_owned()), "{text}");
        }
    }
}
