//! Outil `calculer` : arithmétique exacte pour l'assistant (un petit modèle
//! local se trompe souvent en calculant de tête).
//!
//! Grammaire : expr = terme (('+'|'-') terme)* ; terme = facteur (('*'|'/') facteur)* ;
//! facteur = ('+'|'-') facteur | nombre ['%'] | '(' expr ')'.
//! Les nombres acceptent le point ou la virgule décimale et les espaces de milliers.

pub fn eval(expr: &str) -> Result<f64, String> {
    let tokens = tokenize(expr)?;
    let mut p = Parser {
        tokens: &tokens,
        pos: 0,
    };
    let v = p.expr()?;
    if p.pos != tokens.len() {
        return Err("expression mal formée".into());
    }
    if !v.is_finite() {
        return Err("résultat non défini (division par zéro ?)".into());
    }
    Ok(v)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Tok {
    Num(f64),
    Op(char),
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() || c == '€' {
            i += 1;
        } else if c.is_ascii_digit() || c == '.' || c == ',' {
            let mut text = String::new();
            while i < chars.len() {
                let d = chars[i];
                if d.is_ascii_digit() {
                    text.push(d);
                } else if d == '.' || d == ',' {
                    text.push('.');
                } else if (d == ' ' || d == '\u{a0}' || d == '\u{202f}')
                    && i + 3 < chars.len() + 1
                    && chars
                        .get(i + 1..i + 4)
                        .is_some_and(|g| g.iter().all(|x| x.is_ascii_digit()))
                    && !chars.get(i + 4).is_some_and(|x| x.is_ascii_digit())
                {
                    // Espace de milliers : « 12 345 ».
                } else {
                    break;
                }
                i += 1;
            }
            let v: f64 = text
                .parse()
                .map_err(|_| format!("nombre illisible : {text}"))?;
            out.push(Tok::Num(v));
            if chars.get(i) == Some(&'%') {
                out.push(Tok::Op('*'));
                out.push(Tok::Num(0.01));
                i += 1;
            }
        } else if "+-*/()×÷x".contains(c) {
            let op = match c {
                '×' | 'x' => '*',
                '÷' => '/',
                o => o,
            };
            out.push(Tok::Op(op));
            i += 1;
        } else {
            return Err(format!("caractère non pris en charge : {c}"));
        }
    }
    Ok(out)
}

struct Parser<'a> {
    tokens: &'a [Tok],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<Tok> {
        self.tokens.get(self.pos).copied()
    }

    fn expr(&mut self) -> Result<f64, String> {
        let mut v = self.term()?;
        while let Some(Tok::Op(o @ ('+' | '-'))) = self.peek() {
            self.pos += 1;
            let r = self.term()?;
            v = if o == '+' { v + r } else { v - r };
        }
        Ok(v)
    }

    fn term(&mut self) -> Result<f64, String> {
        let mut v = self.factor()?;
        while let Some(Tok::Op(o @ ('*' | '/'))) = self.peek() {
            self.pos += 1;
            let r = self.factor()?;
            v = if o == '*' { v * r } else { v / r };
        }
        Ok(v)
    }

    fn factor(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some(Tok::Op('-')) => {
                self.pos += 1;
                Ok(-self.factor()?)
            }
            Some(Tok::Op('+')) => {
                self.pos += 1;
                self.factor()
            }
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Ok(n)
            }
            Some(Tok::Op('(')) => {
                self.pos += 1;
                let v = self.expr()?;
                if self.peek() != Some(Tok::Op(')')) {
                    return Err("parenthèse non fermée".into());
                }
                self.pos += 1;
                Ok(v)
            }
            _ => Err("expression mal formée".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::eval;

    #[test]
    fn calcule_juste() {
        assert_eq!(eval("1 + 2 * 3").unwrap(), 7.0);
        assert_eq!(eval("(1250.40 + 980) / 2").unwrap(), 1115.2);
        assert_eq!(eval("12 345,50 - 345,5").unwrap(), 12_000.0);
        assert_eq!(eval("-3 + 5").unwrap(), 2.0);
        assert!((eval("2000 * 3%").unwrap() - 60.0).abs() < 1e-9);
        assert_eq!(eval("10 × 3 ÷ 2").unwrap(), 15.0);
    }

    #[test]
    fn refuse_le_reste() {
        assert!(eval("1 / 0").is_err());
        assert!(eval("(1 + 2").is_err());
        assert!(eval("2 ^ 3").is_err());
        assert!(eval("").is_err());
        assert!(eval("system('ls')").is_err());
    }
}
