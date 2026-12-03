//! Tiny calculator for the launcher's search box.
//!
//! Grammar (usual precedence, `^` right-associative):
//!
//! ```text
//! expr    = term (('+' | '-') term)*
//! term    = power (('*' | '/' | '%' as modulo) power)*      // also × ÷
//! power   = unary ('^' power)?
//! unary   = ('-' | '+') unary | postfix
//! postfix = primary '%'?                                    // 15% = 0.15
//! primary = number | constant | func '(' expr ')' | '(' expr ')'
//! ```
//!
//! Plus the phrase `X% of Y` (also `X % of Y`). `,` is accepted as a decimal
//! separator so Turkish-style input like `2,5 * 4` works. Functions: `sqrt`,
//! `abs`, `ln`, `log` (base 10), `sin`, `cos`, `tan` (radians), `round`,
//! `floor`, `ceil`; constants `pi`, `e`.

/// Does `input` look like something the user wants calculated? A bare
/// number or a word is not; `128 * 4`, `(3)`, `sqrt(2)` and `15% of 240` are.
pub fn looks_like_math(input: &str) -> bool {
    let s = input.trim();
    if s.is_empty() || !(s.chars().any(|c| c.is_ascii_digit()) || s.contains("pi")) {
        return false;
    }
    let has_operator = s
        .chars()
        .skip(1) // a leading `-` alone is just a negative number
        .any(|c| matches!(c, '+' | '-' | '*' | '/' | '^' | '%' | '×' | '÷' | '(' | ')'))
        || s.starts_with('(')
        || FUNCTIONS.iter().any(|f| s.contains(&format!("{f}(")));
    has_operator && evaluate(s).is_some()
}

/// Evaluate `input`; `None` for anything that isn't a finite result.
pub fn evaluate(input: &str) -> Option<f64> {
    let lower = input.trim().to_lowercase();
    if let Some((pct, of)) = split_percent_of(&lower) {
        let p = evaluate(pct)?;
        let base = evaluate(of)?;
        return finite(p / 100.0 * base);
    }
    let tokens = tokenize(&lower)?;
    let mut parser = Parser { tokens, pos: 0 };
    let value = parser.expr()?;
    if parser.pos != parser.tokens.len() {
        return None;
    }
    finite(value)
}

/// Human-friendly result: integers without a fraction, otherwise up to ten
/// significant decimals with trailing zeros removed.
pub fn format(value: f64) -> String {
    if value == value.trunc() && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    let s = format!("{value:.10}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn finite(v: f64) -> Option<f64> {
    v.is_finite().then_some(v)
}

/// `"15% of 240"` → `("15", "240")`.
fn split_percent_of(s: &str) -> Option<(&str, &str)> {
    let (left, right) = s.split_once(" of ")?;
    let left = left.trim().strip_suffix('%')?.trim();
    Some((left, right.trim()))
}

const FUNCTIONS: &[&str] = &[
    "sqrt", "abs", "ln", "log", "sin", "cos", "tan", "round", "floor", "ceil",
];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Num(f64),
    Ident(String),
    Op(char),
    LParen,
    RParen,
}

fn tokenize(s: &str) -> Option<Vec<Token>> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            ' ' | '\t' | '_' => i += 1,
            '0'..='9' | '.' | ',' => {
                let start = i;
                while i < chars.len() && matches!(chars[i], '0'..='9' | '.' | ',') {
                    i += 1;
                }
                let raw: String = chars[start..i].iter().collect();
                // Only one decimal separator per number.
                let normalised = raw.replace(',', ".");
                if normalised.matches('.').count() > 1 {
                    return None;
                }
                out.push(Token::Num(normalised.parse().ok()?));
            }
            'a'..='z' => {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                out.push(Token::Ident(chars[start..i].iter().collect()));
            }
            '+' | '-' | '*' | '/' | '^' | '%' => {
                out.push(Token::Op(c));
                i += 1;
            }
            '×' => {
                out.push(Token::Op('*'));
                i += 1;
            }
            '÷' => {
                out.push(Token::Op('/'));
                i += 1;
            }
            '(' => {
                out.push(Token::LParen);
                i += 1;
            }
            ')' => {
                out.push(Token::RParen);
                i += 1;
            }
            _ => return None,
        }
    }
    Some(out)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let t = self.tokens.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    fn eat(&mut self, token: &Token) -> bool {
        if self.peek() == Some(token) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        loop {
            if self.eat(&Token::Op('+')) {
                value += self.term()?;
            } else if self.eat(&Token::Op('-')) {
                value -= self.term()?;
            } else {
                return Some(value);
            }
        }
    }

    fn term(&mut self) -> Option<f64> {
        let mut value = self.power()?;
        loop {
            if self.eat(&Token::Op('*')) {
                value *= self.power()?;
            } else if self.eat(&Token::Op('/')) {
                value /= self.power()?;
            } else if self.peek() == Some(&Token::Op('%')) && self.starts_operand(self.pos + 1) {
                // `a % b` with an operand after it: modulo.
                self.pos += 1;
                value %= self.power()?;
            } else {
                return Some(value);
            }
        }
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.eat(&Token::Op('^')) {
            let exp = self.power()?;
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        if self.eat(&Token::Op('-')) {
            return Some(-self.unary()?);
        }
        if self.eat(&Token::Op('+')) {
            return self.unary();
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Option<f64> {
        let mut value = self.primary()?;
        // `15%` (not followed by an operand) means 0.15.
        while self.peek() == Some(&Token::Op('%')) && !self.starts_operand(self.pos + 1) {
            self.pos += 1;
            value /= 100.0;
        }
        Some(value)
    }

    fn starts_operand(&self, at: usize) -> bool {
        matches!(
            self.tokens.get(at),
            Some(Token::Num(_) | Token::Ident(_) | Token::LParen)
        )
    }

    fn primary(&mut self) -> Option<f64> {
        match self.next()? {
            Token::Num(n) => Some(n),
            Token::LParen => {
                let v = self.expr()?;
                self.eat(&Token::RParen).then_some(v)
            }
            Token::Ident(name) => match name.as_str() {
                "pi" => Some(std::f64::consts::PI),
                "e" => Some(std::f64::consts::E),
                f if FUNCTIONS.contains(&f) => {
                    if !self.eat(&Token::LParen) {
                        return None;
                    }
                    let arg = self.expr()?;
                    if !self.eat(&Token::RParen) {
                        return None;
                    }
                    Some(match f {
                        "sqrt" => arg.sqrt(),
                        "abs" => arg.abs(),
                        "ln" => arg.ln(),
                        "log" => arg.log10(),
                        "sin" => arg.sin(),
                        "cos" => arg.cos(),
                        "tan" => arg.tan(),
                        "round" => arg.round(),
                        "floor" => arg.floor(),
                        _ => arg.ceil(),
                    })
                }
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn eval(s: &str) -> f64 {
        evaluate(s).unwrap_or_else(|| panic!("{s} did not evaluate"))
    }

    #[test]
    fn arithmetic_and_precedence() {
        assert_eq!(eval("128 * 4"), 512.0);
        assert_eq!(eval("(1920 - 40) / 2"), 940.0);
        assert_eq!(eval("2 + 3 * 4"), 14.0);
        assert_eq!(eval("2 ^ 3 ^ 2"), 512.0);
        assert_eq!(eval("-3 + 5"), 2.0);
        assert_eq!(eval("10 % 4"), 2.0);
        assert_eq!(eval("2,5 * 4"), 10.0);
        assert_eq!(eval("6 × 7"), 42.0);
        assert_eq!(eval("9 ÷ 3"), 3.0);
    }

    #[test]
    fn percentages() {
        assert_eq!(eval("15% of 240"), 36.0);
        assert_eq!(eval("15 % of 240"), 36.0);
        assert_eq!(eval("200 * 15%"), 30.0);
    }

    #[test]
    fn functions_and_constants() {
        assert_eq!(eval("sqrt(16)"), 4.0);
        assert!((eval("2 * pi") - std::f64::consts::TAU).abs() < 1e-12);
        assert_eq!(eval("abs(-2)"), 2.0);
    }

    #[test]
    fn rejects_non_math() {
        assert!(evaluate("firefox").is_none());
        assert!(evaluate("1 / 0").is_none());
        assert!(evaluate("(1 + 2").is_none());
        assert!(!looks_like_math("128"));
        assert!(!looks_like_math("-5"));
        assert!(!looks_like_math("htop"));
        assert!(looks_like_math("128 * 4"));
        assert!(looks_like_math("15% of 240"));
    }

    #[test]
    fn formats_results() {
        assert_eq!(format(512.0), "512");
        assert_eq!(format(0.1 + 0.2), "0.3");
        assert_eq!(format(-2.5), "-2.5");
        assert_eq!(format(1.0 / 3.0), "0.3333333333");
    }
}
