//! Simple math for the search field, such as `3*(4+5)`, `20% of 80` or `sqrt 2`.

/// `None` for anything that isn't a calculation, like a plain number or a name.
pub fn solve(text: &str) -> Option<String> {
    let tokens = tokens(text)?;
    // "7", "-7" and "e" need no answer.
    if matches!(tokens.as_slice(), [_] | [Token::Sign(_), _]) {
        return None;
    }
    value_of(&tokens).map(|value| show(value, 12))
}

/// Like `solve`, but a plain number is fine too.
pub fn number_of(text: &str) -> Option<f64> {
    value_of(&tokens(text)?)
}

fn value_of(tokens: &[Token]) -> Option<f64> {
    let mut reader = Reader { tokens, at: 0, depth: 0 };
    let value = reader.sum()?.number;
    (reader.at == tokens.len() && value.is_finite()).then_some(value)
}

#[derive(Debug, Clone, Copy)]
enum Token {
    Number(f64),
    /// Pi or e. Unlike a number, it may follow another one: `2 pi`.
    Constant(f64),
    Sign(char),
    Call(fn(f64) -> f64),
}

fn tokens(text: &str) -> Option<Vec<Token>> {
    let text: Vec<char> = text.trim().trim_end_matches('=').to_lowercase().chars().collect();
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(&c) = text.get(at) {
        let from = at;
        let run = |good: fn(char) -> bool| text[from..].iter().take_while(|c| good(**c)).count();
        match c {
            ' ' => at += 1,
            '0'..='9' | '.' | ',' => {
                at += run(|c| c.is_ascii_digit() || c == '.' || c == ',');
                tokens.push(Token::Number(number(&text[from..at])?));
            }
            '+' | '-' | '*' | '/' | '^' | '(' | ')' | '%' => {
                tokens.push(Token::Sign(c));
                at += 1;
            }
            '×' | '÷' | '−' => {
                tokens.push(Token::Sign(match c {
                    '×' => '*',
                    '÷' => '/',
                    _ => '-',
                }));
                at += 1;
            }
            _ if c.is_alphabetic() => {
                at += run(char::is_alphabetic);
                let word: String = text[from..at].iter().collect();
                tokens.push(match word.as_str() {
                    "x" | "of" | "times" => Token::Sign('*'),
                    "plus" => Token::Sign('+'),
                    "minus" => Token::Sign('-'),
                    "mod" => return None,
                    "pi" | "π" => Token::Constant(std::f64::consts::PI),
                    "e" => Token::Constant(std::f64::consts::E),
                    "sqrt" => Token::Call(f64::sqrt),
                    "sin" => Token::Call(f64::sin),
                    "cos" => Token::Call(f64::cos),
                    "tan" => Token::Call(f64::tan),
                    "ln" => Token::Call(f64::ln),
                    "log" => Token::Call(f64::log10),
                    "abs" => Token::Call(f64::abs),
                    "round" => Token::Call(f64::round),
                    _ => return None,
                });
            }
            _ => return None,
        }
    }
    (!tokens.is_empty() && tokens.len() < 200).then_some(tokens)
}

/// `1,000.5` and `1.5` and `1,5`. A comma before exactly three digits groups
/// them, any other comma is a decimal point.
fn number(text: &[char]) -> Option<f64> {
    let mut plain = String::new();
    for (index, c) in text.iter().enumerate() {
        if *c != ',' {
            plain.push(*c);
            continue;
        }
        let digits = text[index + 1..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits != 3 {
            plain.push('.');
        }
    }
    plain.parse().ok()
}

struct Reader<'a> {
    tokens: &'a [Token],
    at: usize,
    depth: usize,
}

struct Value {
    number: f64,
    /// `10%`. After a plus or minus it is a part of the left side.
    percent: bool,
}

impl Reader<'_> {
    fn sign(&mut self, wanted: &[char]) -> Option<char> {
        match self.tokens.get(self.at) {
            Some(Token::Sign(c)) if wanted.contains(c) => {
                self.at += 1;
                Some(*c)
            }
            _ => None,
        }
    }

    fn sum(&mut self) -> Option<Value> {
        let mut left = self.product()?;
        while let Some(sign) = self.sign(&['+', '-']) {
            let right = self.product()?;
            let part = if right.percent { left.number * right.number } else { right.number };
            let number = if sign == '+' { left.number + part } else { left.number - part };
            left = Value { number, percent: false };
        }
        Some(left)
    }

    fn product(&mut self) -> Option<Value> {
        let mut left = self.power()?;
        loop {
            let sign = self.sign(&['*', '/']);
            // `2(3+4)` and `2 pi` mean a product too.
            let implied = matches!(
                self.tokens.get(self.at),
                Some(Token::Sign('(') | Token::Call(_) | Token::Constant(_))
            );
            if sign.is_none() && !implied {
                return Some(left);
            }
            let right = self.power()?.number;
            let number = if sign == Some('/') { left.number / right } else { left.number * right };
            left = Value { number, percent: false };
        }
    }

    fn power(&mut self) -> Option<Value> {
        if let Some(sign) = self.sign(&['-', '+']) {
            let value = self.power()?;
            let number = if sign == '-' { -value.number } else { value.number };
            return Some(Value { number, ..value });
        }
        let base = self.single()?;
        if self.sign(&['^']).is_some() {
            let number = base.number.powf(self.power()?.number);
            return Some(Value { number, percent: false });
        }
        Some(base)
    }

    fn single(&mut self) -> Option<Value> {
        self.depth += 1;
        let token = (self.depth < 50).then(|| self.tokens.get(self.at)).flatten()?;
        self.at += 1;
        let mut number = match token {
            Token::Number(number) | Token::Constant(number) => *number,
            Token::Call(call) => call(self.single()?.number),
            Token::Sign('(') => {
                let value = self.sum()?.number;
                // A missing bracket at the end is fine while somebody types.
                if self.sign(&[')']).is_none() && self.at < self.tokens.len() {
                    return None;
                }
                value
            }
            Token::Sign(_) => return None,
        };
        self.depth -= 1;
        let percent = self.sign(&['%']).is_some();
        if percent {
            number /= 100.0;
        }
        Some(Value { number, percent })
    }
}

/// Twelve digits are enough to be right and few enough to hide that 0.1 + 0.2
/// isn't quite 0.3.
pub fn show(value: f64, digits: i32) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let size = value.abs().log10().floor() as i32;
    if !(-6..15).contains(&size) {
        return format!("{value:.6e}");
    }
    let text = format!("{value:.*}", (digits - 1 - size).clamp(0, 17) as usize);
    if text.contains('.') {
        text.trim_end_matches(['0']).trim_end_matches('.').into()
    } else {
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calculations() {
        for (text, answer) in [
            ("1+2*3", "7"),
            ("(1+2)*3", "9"),
            ("2^3^2", "512"),
            ("-2^2", "-4"),
            ("0.1+0.2", "0.3"),
            ("10/4", "2.5"),
            ("1,000.5 + 1", "1001.5"),
            ("1,5*2", "3"),
            ("20% of 80", "16"),
            ("200 + 10%", "220"),
            ("50%", "0.5"),
            ("2(3+4)", "14"),
            ("2 pi", "6.28318530718"),
            ("sqrt(16)", "4"),
            ("sqrt 16 + 1", "5"),
            ("6 x 7", "42"),
            ("6×7=", "42"),
            ("(1+2", "3"),
            ("(2)(3)", "6"),
            ("10 - 2 - 3", "5"),
            ("2*-3", "-6"),
            ("1/3", "0.333333333333"),
        ] {
            assert_eq!(solve(text).as_deref(), Some(answer), "{text}");
        }
    }

    #[test]
    fn names_and_half_finished_input_are_not_math() {
        for text in [
            "",
            "7",
            "-7",
            "e",
            "3d viewer",
            "1/0",
            "2+",
            "*3",
            "1..2+1",
            "())",
            "x",
            "7-zip",
            "2025 12",
        ] {
            assert_eq!(solve(text), None, "{text}");
        }
        assert_eq!(solve(&"(".repeat(150)), None);
        assert_eq!(solve(&format!("1{}", "+1".repeat(90))).as_deref(), Some("91"));
    }

    #[test]
    fn large_and_small_numbers() {
        assert_eq!(solve("2^70").as_deref(), Some("1.180592e21"));
        assert_eq!(solve("123456789*1000").as_deref(), Some("123456789000"));
        assert_eq!(solve("1/10^9").as_deref(), Some("1.000000e-9"));
    }
}
