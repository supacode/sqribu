//! Reads JSON.

/// How many lists can be inside of each other.
const DEEPEST: usize = 100;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    Number(f64),
    Text(String),
    List(Vec<Json>),
    /// In the order of the file.
    Object(Vec<(String, Json)>),
}

impl Json {
    /// An error says in which line it is.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut reader = Reader { text: text.strip_prefix('\u{feff}').unwrap_or(text), at: 0 };
        let value = reader.value(0).and_then(|value| if reader.next().is_none() { Ok(value) } else { Err(key!("core.json.something_after_the_end")) });
        value.map_err(|problem| {
            let before = reader.text.get(..reader.at).unwrap_or(reader.text);
            t!("core.json.line_n_problem", n = before.matches('\n').count() + 1, problem = t!(problem))
        })
    }

    /// What an object has under a name. The last one counts.
    pub fn get(&self, name: &str) -> &Self {
        const NULL: &Json = &Json::Null;
        match self {
            Self::Object(entries) => entries.iter().rfind(|(other, _)| other == name).map_or(NULL, |(_, value)| value),
            _ => NULL,
        }
    }

    pub fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// Nothing for what is not a list.
    pub fn list(&self) -> &[Self] {
        match self {
            Self::List(list) => list,
            _ => &[],
        }
    }

    /// A text in quotes.
    pub fn quoted(text: &str) -> String {
        let mut quoted = String::from('"');
        for letter in text.chars() {
            match letter {
                '"' | '\\' => quoted.extend(['\\', letter]),
                '\0'..'\u{20}' => quoted += &format!("\\u{:04x}", u32::from(letter)),
                _ => quoted.push(letter),
            }
        }
        quoted.push('"');
        quoted
    }
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

type Result_<T> = Result<T, &'static str>;

impl Reader<'_> {
    /// The next letter that is not a space.
    fn next(&mut self) -> Option<u8> {
        let rest = &self.text.as_bytes()[self.at..];
        self.at += rest.iter().take_while(|byte| b" \t\r\n".contains(byte)).count();
        self.text.as_bytes().get(self.at).copied()
    }

    fn takes(&mut self, letter: u8) -> bool {
        let is_next = self.next() == Some(letter);
        self.at += usize::from(is_next);
        is_next
    }

    fn value(&mut self, depth: usize) -> Result_<Json> {
        if depth > DEEPEST {
            return Err(key!("core.json.too_many_lists_inside_of_each_other"));
        }
        match self.next().ok_or(key!("core.json.it_ends_too_early"))? {
            b'"' => self.string().map(Json::Text),
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                while !self.takes(b']') {
                    if !list.is_empty() && !self.takes(b',') {
                        return Err(key!("core.json.a_or_is_missing"));
                    }
                    list.push(self.value(depth + 1)?);
                }
                Ok(Json::List(list))
            }
            b'{' => {
                self.at += 1;
                let mut entries = Vec::new();
                while !self.takes(b'}') {
                    if !entries.is_empty() && !self.takes(b',') {
                        return Err(key!("core.json.a_or_is_missing_2"));
                    }
                    if self.next() != Some(b'"') {
                        return Err(key!("core.json.a_name_in_quotes_is_missing"));
                    }
                    let name = self.string()?;
                    if !self.takes(b':') {
                        return Err(key!("core.json.a_is_missing"));
                    }
                    entries.push((name, self.value(depth + 1)?));
                }
                Ok(Json::Object(entries))
            }
            _ => self.word(),
        }
    }

    /// A number or one of three words.
    fn word(&mut self) -> Result_<Json> {
        let rest = &self.text[self.at..];
        let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c)).unwrap_or(rest.len());
        let word = &rest[..end];
        let value = match word {
            "null" => Json::Null,
            "true" => Json::Bool(true),
            "false" => Json::Bool(false),
            // Rust also knows numbers like "inf" and "+1".
            _ if word.starts_with(|c: char| c == '-' || c.is_ascii_digit()) && !word.contains(['i', 'n', 'N']) => {
                Json::Number(word.parse().map_err(|_| key!("core.json.a_number_is_wrong"))?)
            }
            _ => return Err(key!("core.json.something_that_makes_no_sense")),
        };
        self.at += end;
        Ok(value)
    }

    /// The text in the quotes that come next.
    fn string(&mut self) -> Result_<String> {
        self.at += 1;
        let mut text = String::new();
        loop {
            let rest = &self.text[self.at..];
            let end = rest.find(|c: char| c == '"' || c == '\\' || c < ' ').ok_or(key!("core.json.a_text_has_no_end"))?;
            text += &rest[..end];
            self.at += end + 1;
            match rest.as_bytes()[end] {
                b'"' => return Ok(text),
                b'\\' => text.push(self.escaped()?),
                _ => return Err(key!("core.json.a_text_goes_on_in_the_next")),
            }
        }
    }

    /// What stands for a letter after a backslash.
    fn escaped(&mut self) -> Result_<char> {
        const WRONG: &str = key!("core.json.something_after_a_makes_no_sense");
        let letter = *self.text.as_bytes().get(self.at).ok_or(WRONG)?;
        self.at += 1;
        Ok(match letter {
            b'"' | b'\\' | b'/' => char::from(letter),
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.unit().ok_or(WRONG)?;
                // Letters beyond the first 65536 take two.
                let pair = matches!(first, 0xd800..0xdc00) && self.text[self.at..].starts_with("\\u");
                if !pair {
                    return Ok(char::from_u32(first).unwrap_or(char::REPLACEMENT_CHARACTER));
                }
                self.at += 2;
                let second = self.unit().ok_or(WRONG)?;
                let letter = second.checked_sub(0xdc00).filter(|low| *low < 0x400).map(|low| 0x10000 + ((first - 0xd800) << 10) + low);
                letter.and_then(char::from_u32).unwrap_or(char::REPLACEMENT_CHARACTER)
            }
            _ => {
                // It may be the first byte of several.
                self.at -= 1;
                return Err(WRONG);
            }
        })
    }

    /// Four hex digits.
    fn unit(&mut self) -> Option<u32> {
        let digits = self.text.get(self.at..self.at + 4).filter(|digits| digits.bytes().all(|byte| byte.is_ascii_hexdigit()))?;
        self.at += 4;
        u32::from_str_radix(digits, 16).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_every_kind() {
        let json = Json::parse("\u{feff} {\"a\": [1, -2.5e1, true, false, null, \"x\\n\\u00fc\\ud83d\\ude00\"], \"b\": {}, \"a b\": [], \"b\": 3}\n").unwrap();
        let Json::Text(text) = &json.get("a").list()[5] else { panic!() };
        assert_eq!(text, "x\nü😀");
        assert_eq!(json.get("a").list()[..5], [Json::Number(1.0), Json::Number(-25.0), Json::Bool(true), Json::Bool(false), Json::Null]);
        assert_eq!((json.get("b"), json.get("c"), json.get("b").get("d")), (&Json::Number(3.0), &Json::Null, &Json::Null));
        assert!(json.get("a b").list().is_empty() && json.get("a").text().is_none());
        let odd = "say \"\\\n\u{1}ü";
        assert_eq!(Json::parse(&Json::quoted(odd)).unwrap().text(), Some(odd));
    }

    #[test]
    fn mistakes_say_where_they_are() {
        for (text, problem) in [
            ("", "Line 1: it ends too early"),
            ("{\n\"a\": 1\n\"b\": 2}", "Line 3: a , or } is missing"),
            ("[1,]", "Line 1: something that makes no sense"),
            ("{a: 1}", "Line 1: a name in quotes is missing"),
            ("{\"a\" 1}", "Line 1: a : is missing"),
            ("[\"a", "Line 1: a text has no end"),
            ("[\"\\x\"]", "Line 1: something after a \\ makes no sense"),
            ("\"\\ü\"", "Line 1: something after a \\ makes no sense"),
            ("\"\\u12\"", "Line 1: something after a \\ makes no sense"),
            ("[1] 2", "Line 1: something after the end"),
            ("1.2.3", "Line 1: a number is wrong"),
            ("-inf", "Line 1: something that makes no sense"),
        ] {
            assert_eq!(Json::parse(text), Err(problem.to_owned()), "{text}");
        }
        assert!(Json::parse(&"[".repeat(1_000_000)).unwrap_err().contains("too many"));
        assert_eq!(Json::parse("\"\\ud83d\\u0041\"").unwrap().text(), Some("\u{fffd}"));
    }
}
