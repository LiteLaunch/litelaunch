//! Calculator: recursive-descent parser over f64.
//! + - * / ^ % (mod), parentheses, unary minus, `,` or `.` as decimal point,
//! functions sqrt abs ln log sin cos tan round floor ceil, constants pi and e.

/// Evaluates `s` if it looks like a calculation (has an operator or a function), not a bare number.
pub fn eval(s: &str) -> Option<f64> {
    let s = s.trim();
    let mathy = s.chars().any(|c| "+-*/^%()".contains(c) || c.is_ascii_alphabetic());
    if s.is_empty() || !mathy || !s.chars().any(|c| c.is_ascii_digit() || c == 'p' || c == 'e') {
        return None;
    }
    let mut p = Parser { s: s.as_bytes(), i: 0, list: false, depth: 0 };
    let v = p.expr()?;
    p.ws();
    (p.i == p.s.len() && v.is_finite()).then_some(v)
}

/// HEX is an output format, so it only wraps the full expression.
pub fn result(s: &str) -> Option<String> {
    let s = s.trim();
    if s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("hex(")) {
        let mut p = Parser { s: s.as_bytes(), i: 4, list: false, depth: 0 };
        let v = p.expr()?;
        if !p.eat(b')') || p.i != s.len() { return None; }
        if v.fract() != 0.0 || v.abs() >= (1u64 << 53) as f64 {
            return None;
        }
        let sign = if v < 0.0 { "-" } else { "" };
        return Some(format!("{sign}0x{:X}", v.abs() as u64));
    }
    eval(s).map(format)
}

pub fn format(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 {
        return format!("{}", v as i64);
    }
    let s = format!("{:.10}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
    list: bool,
    depth: u8,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: u8) -> bool {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        loop {
            if self.eat(b'+') {
                v += self.term()?;
            } else if self.eat(b'-') {
                v -= self.term()?;
            } else {
                return Some(v);
            }
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.unary()?;
        loop {
            if self.eat(b'*') {
                v *= self.unary()?;
            } else if self.eat(b'/') {
                v /= self.unary()?;
            } else if self.eat(b'%') {
                v %= self.unary()?;
            } else {
                return Some(v);
            }
        }
    }

    fn unary(&mut self) -> Option<f64> {
        if self.depth >= 64 { return None; }
        self.depth += 1;
        let v = self.signed();
        self.depth -= 1;
        v.filter(|x| x.is_finite())
    }

    fn signed(&mut self) -> Option<f64> {
        if self.eat(b'-') {
            return Some(-self.unary()?);
        }
        if self.eat(b'+') {
            return self.unary();
        }
        self.power()
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.atom()?;
        // Right-associative; the exponent may carry its own sign: 2^-1.
        if self.eat(b'^') { Some(base.powf(self.unary()?)) } else { Some(base) }
    }

    fn atom(&mut self) -> Option<f64> {
        self.ws();
        if self.eat(b'(') {
            let v = self.expr()?;
            return self.eat(b')').then_some(v);
        }
        let start = self.i;
        if self.s.get(self.i)?.is_ascii_alphabetic() {
            while self.i < self.s.len() && self.s[self.i].is_ascii_alphabetic() {
                self.i += 1;
            }
            let name = std::str::from_utf8(&self.s[start..self.i]).ok()?.to_ascii_lowercase();
            return match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                "round" if self.eat(b'(') => {
                    let x = self.expr()?;
                    let digits = if self.eat(b';') { self.expr()? } else { 0.0 };
                    if !self.eat(b')') || digits.fract() != 0.0 || !(0.0..=10.0).contains(&digits) {
                        return None;
                    }
                    let scale = 10_f64.powi(digits as i32);
                    Some(if x.fract() == 0.0 { x } else { (x * scale).round() / scale })
                }
                "min" | "max" => {
                    if !self.eat(b'(') { return None; }
                    let outer = self.list;
                    self.list = true;
                    let mut value = self.expr()?;
                    while self.eat(b',') {
                        let next = self.expr()?;
                        if !value.is_finite() || !next.is_finite() { return None; }
                        value = if name == "min" { value.min(next) } else { value.max(next) };
                    }
                    self.list = outer;
                    self.eat(b')').then_some(value)
                }
                _ => {
                    if self.depth >= 64 { return None; }
                    self.depth += 1;
                    let x = self.atom()?;
                    self.depth -= 1;
                    Some(match name.as_str() {
                        "sqrt" => x.sqrt(),
                        "abs" => x.abs(),
                        "ln" => x.ln(),
                        "log" => x.log10(),
                        "sin" => x.sin(),
                        "cos" => x.cos(),
                        "tan" => x.tan(),
                        "round" => x.round(),
                        "floor" => x.floor(),
                        "ceil" => x.ceil(),
                        _ => return None,
                    })
                }
            };
        }
        if self.s.get(start) == Some(&b'0') {
            let radix = match self.s.get(start + 1) {
                Some(b'x' | b'X') => 16,
                Some(b'b' | b'B') => 2,
                _ => 0,
            };
            if radix != 0 {
                self.i += 2;
                while self.s.get(self.i).is_some_and(|&c| (c as char).is_digit(radix)) {
                    self.i += 1;
                }
                let digits = std::str::from_utf8(&self.s[start + 2..self.i]).ok()?;
                let value = u64::from_str_radix(digits, radix).ok()?;
                return (value <= (1 << 53) - 1).then_some(value as f64);
            }
        }
        while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || self.s[self.i] == b'.' || (!self.list && self.s[self.i] == b',')) {
            self.i += 1;
        }
        std::str::from_utf8(&self.s[start..self.i]).ok()?.replace(',', ".").parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radix_and_lists() {
        assert_eq!(eval("0xFF"), Some(255.0));
        assert_eq!(eval("0B1010 + 0xff"), Some(265.0));
        assert_eq!(eval("min(1,2,3)"), Some(1.0));
        assert_eq!(eval("max(-2, min(2.5, 3), sqrt(4)) + 1,5"), Some(4.0));
        for bad in ["min()", "min(1,)", "max(0/0,1)", "0x", "0b102", "0x20000000000001"] {
            assert_eq!(eval(bad), None, "{bad}");
        }
    }

    #[test]
    fn output_and_precision() {
        assert_eq!(result("hex(255)").as_deref(), Some("0xFF"));
        assert_eq!(result("HEX(-max(0b11,10))").as_deref(), Some("-0xA"));
        assert_eq!(eval("round(1,235;2)"), Some(1.24));
        assert_eq!(eval("max(round(-2.55;1),-3)"), Some(-2.6));
        assert_eq!(eval("round(2,5)"), Some(3.0));
        assert_eq!(eval(&format!("{}1", "-".repeat(5000))), None);
        for bad in ["hex(1)+(2)", "hex(1.2)", "hex(2^53)", "round(1;)", "round(1;-1)", "round(1;1.5)", "round(2;11)"] {
            assert_eq!(result(bad), None, "{bad}");
        }
    }

    #[test]
    fn basics() {
        assert_eq!(eval("2+2*2"), Some(6.0));
        assert_eq!(eval("(1+2)^2"), Some(9.0));
        assert_eq!(eval("2^-1"), Some(0.5));
        assert_eq!(eval("-3 + 1,5"), Some(-1.5));
        assert_eq!(eval("10 % 4"), Some(2.0));
        assert_eq!(eval("sqrt(16)+1"), Some(5.0));
        assert_eq!(eval("42"), None);
        assert_eq!(eval("chrome"), None);
        assert_eq!(eval("2+"), None);
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(1e3), "1000");
    }
}
