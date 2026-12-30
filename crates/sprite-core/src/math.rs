//! Working out what was typed as a formula, such as `12*(3+4)`.

use std::fmt;

/// More than that is no formula that someone has typed.
const MOST_LETTERS: usize = 300;
/// How many parentheses, signs and powers can be inside of each other.
const DEEPEST: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MathError {
    /// It is no formula, or not a whole one.
    NotMath,
    DividedByZero,
    TooLarge,
    /// Such as the root of -1.
    Undefined,
    TooLong,
}

impl fmt::Display for MathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotMath => t!("core.math.this_cant_be_calculated"),
            Self::DividedByZero => t!("core.math.nothing_can_be_divided_by_0"),
            Self::TooLarge => t!("core.math.the_result_is_too_large"),
            Self::Undefined => t!("core.math.this_has_no_result"),
            Self::TooLong => t!("core.math.this_is_too_long_to_calculate"),
        })
    }
}

/// The value of a formula with `+ - * / % ^`, parentheses, `pi`, `e`, and functions
/// such as `sqrt(2)` and `max(3, 4)`. Angles are in radians.
pub fn calculate(text: &str) -> Result<f64, MathError> {
    if text.chars().count() > MOST_LETTERS {
        return Err(MathError::TooLong);
    }
    let mut reader = Reader { rest: text, depth: 0 };
    let value = reader.sum()?;
    if reader.next().is_some() { Err(MathError::NotMath) } else { Ok(value) }
}

/// A result as text, without the errors that come from counting in twos.
pub fn number_text(value: f64) -> String {
    let size = value.abs();
    if size == 0.0 {
        return "0".into();
    }
    if !(1e-6..1e15).contains(&size) {
        let text = format!("{value:.11e}");
        let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
        return format!("{}e{power}", without_zeros(digits));
    }
    if value.fract() == 0.0 {
        return format!("{value:.0}");
    }
    // Twelve digits in all.
    let places = (11 - size.log10().floor() as i32).max(0) as usize;
    without_zeros(&format!("{value:.places$}")).to_owned()
}

fn without_zeros(digits: &str) -> &str {
    if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.') } else { digits }
}

fn checked(value: f64) -> Result<f64, MathError> {
    if value.is_nan() {
        Err(MathError::Undefined)
    } else if value.is_infinite() {
        Err(MathError::TooLarge)
    } else {
        Ok(value)
    }
}

struct Reader<'a> {
    rest: &'a str,
    depth: usize,
}

impl Reader<'_> {
    /// The next letter that is no space.
    fn next(&mut self) -> Option<char> {
        self.rest = self.rest.trim_start();
        self.rest.chars().next()
    }

    /// Goes past one of these letters if it is next.
    fn take(&mut self, letters: &[char]) -> Option<char> {
        let letter = self.next().filter(|letter| letters.contains(letter))?;
        self.rest = &self.rest[letter.len_utf8()..];
        Some(letter)
    }

    fn deeper<T>(&mut self, read: impl FnOnce(&mut Self) -> Result<T, MathError>) -> Result<T, MathError> {
        if self.depth == DEEPEST {
            return Err(MathError::TooLong);
        }
        self.depth += 1;
        let read = read(self);
        self.depth -= 1;
        read
    }

    fn sum(&mut self) -> Result<f64, MathError> {
        let mut value = self.product()?;
        while let Some(sign) = self.take(&['+', '-', '−']) {
            let next = self.product()?;
            value = checked(if sign == '+' { value + next } else { value - next })?;
        }
        Ok(value)
    }

    fn product(&mut self) -> Result<f64, MathError> {
        let mut value = self.signed()?;
        while let Some(sign) = self.take(&['*', '×', '·', '/', '÷', '%']) {
            let next = self.signed()?;
            value = checked(match sign {
                '*' | '×' | '·' => value * next,
                _ if next == 0.0 => return Err(MathError::DividedByZero),
                '%' => value % next,
                _ => value / next,
            })?;
        }
        Ok(value)
    }

    fn signed(&mut self) -> Result<f64, MathError> {
        match self.take(&['+', '-', '−']) {
            Some('+') => self.deeper(Self::signed),
            Some(_) => self.deeper(Self::signed).map(|value| -value),
            None => self.power(),
        }
    }

    /// Goes before a sign in front of it, and from right to left.
    fn power(&mut self) -> Result<f64, MathError> {
        let base = self.value()?;
        if self.take(&['^']).is_none() {
            return Ok(base);
        }
        let power = self.deeper(Self::signed)?;
        if base == 0.0 && power < 0.0 {
            return Err(MathError::DividedByZero);
        }
        checked(base.powf(power))
    }

    fn value(&mut self) -> Result<f64, MathError> {
        if self.take(&['(']).is_some() {
            let value = self.deeper(Self::sum)?;
            return self.take(&[')']).map(|_| value).ok_or(MathError::NotMath);
        }
        match self.next() {
            Some(letter) if letter.is_ascii_digit() || letter == '.' => self.number(),
            Some(letter) if letter.is_ascii_alphabetic() => self.name(),
            _ => Err(MathError::NotMath),
        }
    }

    fn number(&mut self) -> Result<f64, MathError> {
        let digits = |text: &str| text.bytes().take_while(u8::is_ascii_digit).count();
        let mut end = digits(self.rest);
        if self.rest[end..].starts_with('.') {
            end += 1;
            end += digits(&self.rest[end..]);
        }
        // As results are written that are very large or small.
        if let Some(power) = self.rest[end..].strip_prefix(['e', 'E']) {
            let sign = usize::from(power.starts_with(['+', '-']));
            let count = digits(&power[sign..]);
            if count > 0 {
                end += 1 + sign + count;
            }
        }
        let (number, rest) = self.rest.split_at(end);
        self.rest = rest;
        number.parse().map_err(|_| MathError::NotMath).and_then(checked)
    }

    /// A number that has a name, or a function.
    fn name(&mut self) -> Result<f64, MathError> {
        let end = self.rest.find(|letter: char| !letter.is_ascii_alphanumeric()).unwrap_or(self.rest.len());
        let (name, rest) = self.rest.split_at(end);
        let name = name.to_ascii_lowercase();
        self.rest = rest;
        match name.as_str() {
            "pi" => return Ok(std::f64::consts::PI),
            "e" => return Ok(std::f64::consts::E),
            _ => {}
        }
        if self.take(&['(']).is_none() {
            return Err(MathError::NotMath);
        }
        let mut values = vec![self.deeper(Self::sum)?];
        while self.take(&[',', ';']).is_some() {
            values.push(self.deeper(Self::sum)?);
        }
        if self.take(&[')']).is_none() {
            return Err(MathError::NotMath);
        }
        let value = match (name.as_str(), &values[..]) {
            ("min", all) => all.iter().copied().fold(f64::INFINITY, f64::min),
            ("max", all) => all.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            ("pow", [base, power]) if *base == 0.0 && *power < 0.0 => return Err(MathError::DividedByZero),
            ("pow", [base, power]) => base.powf(*power),
            ("atan2", [y, x]) => y.atan2(*x),
            ("abs", [x]) => x.abs(),
            ("round", [x]) => x.round(),
            ("floor", [x]) => x.floor(),
            ("ceil", [x]) => x.ceil(),
            ("sqrt", [x]) => x.sqrt(),
            ("exp", [x]) => x.exp(),
            ("ln" | "log" | "log10", [x]) if *x <= 0.0 => return Err(MathError::Undefined),
            ("ln", [x]) => x.ln(),
            ("log" | "log10", [x]) => x.log10(),
            ("sin", [x]) => x.sin(),
            ("cos", [x]) => x.cos(),
            ("tan", [x]) => x.tan(),
            ("asin", [x]) => x.asin(),
            ("acos", [x]) => x.acos(),
            ("atan", [x]) => x.atan(),
            _ => return Err(MathError::NotMath),
        };
        checked(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(formula: &str) -> String {
        calculate(formula).map_or_else(|error| format!("{error:?}"), number_text)
    }

    #[test]
    fn formulas_have_the_usual_order() {
        for (formula, result) in [
            ("12*(3+4)", "84"),
            (" 1 + 2 * 3 - 4 / 8 ", "6.5"),
            ("10 - 3 - 2", "5"),
            ("64/4/2", "8"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("2^-1", "0.5"),
            ("--3 - -+4", "7"),
            ("17 % 5", "2"),
            ("6 × 7 ÷ 2 − 1", "20"),
            (".5 + 1.", "1.5"),
            ("1e3 + 2E-1", "1000.2"),
            ("2*pi", "6.28318530718"),
            ("e", "2.71828182846"),
            ("sqrt(2)^2", "2"),
            ("max(1, min(9, 4), 2)", "4"),
            ("Round(2.5) + floor(-0.5) + ceil(0.2)", "3"),
            ("sin(pi/2) + cos(0) + log(1000) + ln(e)", "6"),
            ("pow(2, 10)", "1024"),
        ] {
            assert_eq!(text(formula), result, "{formula}");
        }
    }

    #[test]
    fn what_can_not_be_calculated() {
        for formula in ["", " ", "1+", "*2", "(1", "1)", "1 2", "2(3)", "x", "sqrt", "sqrt()", "sqrt(1, 2)", "1..2", "3 px", "8-bit", "é", "max(1,)"] {
            assert_eq!(calculate(formula), Err(MathError::NotMath), "{formula}");
        }
        for formula in ["1/0", "5 % 0", "1/(2-2)", "0^-1", "pow(0, -2)"] {
            assert_eq!(calculate(formula), Err(MathError::DividedByZero), "{formula}");
        }
        for formula in ["9^9^9", "1e999", "1e308*10", "exp(1000)"] {
            assert_eq!(calculate(formula), Err(MathError::TooLarge), "{formula}");
        }
        for formula in ["sqrt(-1)", "(-8)^0.5", "ln(0)", "log(-1)", "asin(2)"] {
            assert_eq!(calculate(formula), Err(MathError::Undefined), "{formula}");
        }
    }

    #[test]
    fn deep_and_long_ones_end_early() {
        let inside = |depth: usize| format!("{}1{}", "(".repeat(depth), ")".repeat(depth));
        assert_eq!(calculate(&inside(DEEPEST)), Ok(1.0));
        assert_eq!(calculate(&inside(DEEPEST + 1)), Err(MathError::TooLong));
        assert_eq!(calculate(&"-".repeat(200)), Err(MathError::TooLong));
        assert_eq!(calculate(&format!("1{}", "^1".repeat(100))), Err(MathError::TooLong));
        assert_eq!(calculate(&"1".repeat(100_000)), Err(MathError::TooLong));
        assert_eq!(calculate(&format!("1{}", "+1".repeat(140))), Ok(141.0));
    }

    #[test]
    fn results_are_short() {
        for (value, text) in [
            (0.1 + 0.2, "0.3"),
            (-0.0, "0"),
            (1.0 / 3.0, "0.333333333333"),
            (123456789.125, "123456789.125"),
            (999_999_999_999_999.0, "999999999999999"),
            (1e15, "1e15"),
            (-2.5e20, "-2.5e20"),
            (1.5e-9, "1.5e-9"),
            (99.999_999_999_999, "100"),
        ] {
            assert_eq!(number_text(value), text);
        }
    }
}
