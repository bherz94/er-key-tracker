//! Requirement expressions as written in the randomizer's `annotations.txt`.
//!
//! Grammar (same as the randomizer's Pidgin parser): identifiers made of
//! letters, digits and `_`, combined with `AND`, `OR` and parentheses.
//! `AND` binds tighter than `OR`.

use anyhow::{bail, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    True,
    False,
    Name(String),
    And(Vec<Expr>),
    Or(Vec<Expr>),
    /// At least `n` of the sub-expressions must hold (Great Rune counts).
    AtLeast(usize, Vec<Expr>),
}

impl Expr {
    pub fn parse(src: &str) -> Result<Expr> {
        let tokens = tokenize(src)?;
        let mut p = Parser { tokens, pos: 0 };
        let e = p.or_expr()?;
        if p.pos != p.tokens.len() {
            bail!("unexpected token {:?} in {:?}", p.tokens[p.pos], src);
        }
        Ok(e)
    }

    /// Evaluate with a lookup for names. Unknown names should return `false`.
    pub fn eval(&self, lookup: &mut dyn FnMut(&str) -> bool) -> bool {
        match self {
            Expr::True => true,
            Expr::False => false,
            Expr::Name(n) => lookup(n),
            Expr::And(xs) => xs.iter().all(|x| x.eval(lookup)),
            Expr::Or(xs) => xs.iter().any(|x| x.eval(lookup)),
            Expr::AtLeast(n, xs) => xs.iter().filter(|x| x.eval(lookup)).count() >= *n,
        }
    }

    /// Every name the expression mentions.
    pub fn names<'a>(&'a self, out: &mut Vec<&'a str>) {
        match self {
            Expr::Name(n) => out.push(n),
            Expr::And(xs) | Expr::Or(xs) | Expr::AtLeast(_, xs) => xs.iter().for_each(|x| x.names(out)),
            _ => {}
        }
    }

    /// Replace names with whole expressions (config variables), recursively.
    pub fn substitute(&self, vars: &dyn Fn(&str) -> Option<Expr>) -> Expr {
        self.substitute_depth(vars, 0)
    }

    fn substitute_depth(&self, vars: &dyn Fn(&str) -> Option<Expr>, depth: usize) -> Expr {
        if depth > 16 {
            return self.clone();
        }
        match self {
            Expr::Name(n) => match vars(n) {
                Some(e) => e.substitute_depth(vars, depth + 1),
                None => self.clone(),
            },
            Expr::And(xs) => Expr::And(xs.iter().map(|x| x.substitute_depth(vars, depth)).collect()),
            Expr::Or(xs) => Expr::Or(xs.iter().map(|x| x.substitute_depth(vars, depth)).collect()),
            Expr::AtLeast(n, xs) => Expr::AtLeast(*n, xs.iter().map(|x| x.substitute_depth(vars, depth)).collect()),
            _ => self.clone(),
        }
    }

    /// Human-readable form, used for "why is this locked" text.
    pub fn display(&self) -> String {
        match self {
            Expr::True => "always".into(),
            Expr::False => "never".into(),
            Expr::Name(n) => n.clone(),
            Expr::And(xs) => join(xs, " AND "),
            Expr::Or(xs) => join(xs, " OR "),
            Expr::AtLeast(n, xs) => format!("{} of [{}]", n, join(xs, ", ")),
        }
    }
}

fn join(xs: &[Expr], sep: &str) -> String {
    xs.iter()
        .map(|x| match x {
            Expr::And(_) | Expr::Or(_) => format!("({})", x.display()),
            _ => x.display(),
        })
        .collect::<Vec<_>>()
        .join(sep)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    And,
    Or,
    LParen,
    RParen,
}

fn tokenize(src: &str) -> Result<Vec<Tok>> {
    let mut out = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '(' {
            out.push(Tok::LParen);
            i += 1;
        } else if c == ')' {
            out.push(Tok::RParen);
            i += 1;
        } else if c.is_ascii_alphanumeric() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            out.push(match word.as_str() {
                "AND" => Tok::And,
                "OR" => Tok::Or,
                _ => Tok::Ident(word),
            });
        } else {
            bail!("unexpected character {:?} in {:?}", c, src);
        }
    }
    Ok(out)
}

struct Parser {
    tokens: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.pos)
    }

    fn or_expr(&mut self) -> Result<Expr> {
        let mut parts = vec![self.and_expr()?];
        while self.peek() == Some(&Tok::Or) {
            self.pos += 1;
            parts.push(self.and_expr()?);
        }
        Ok(if parts.len() == 1 { parts.pop().unwrap() } else { Expr::Or(parts) })
    }

    fn and_expr(&mut self) -> Result<Expr> {
        let mut parts = vec![self.atom()?];
        while self.peek() == Some(&Tok::And) {
            self.pos += 1;
            parts.push(self.atom()?);
        }
        Ok(if parts.len() == 1 { parts.pop().unwrap() } else { Expr::And(parts) })
    }

    fn atom(&mut self) -> Result<Expr> {
        match self.tokens.get(self.pos).cloned() {
            Some(Tok::LParen) => {
                self.pos += 1;
                let e = self.or_expr()?;
                if self.peek() != Some(&Tok::RParen) {
                    bail!("missing ')'");
                }
                self.pos += 1;
                Ok(e)
            }
            Some(Tok::Ident(w)) => {
                self.pos += 1;
                Ok(match w.as_str() {
                    "true" => Expr::True,
                    "false" => Expr::False,
                    _ => Expr::Name(w),
                })
            }
            t => bail!("unexpected {:?}", t),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leyndell_req() {
        let e = Expr::parse(
            "runes_leyndell AND ((outskirts AND draconic) OR (deeproot AND fiaschampions)) AND (noearlymedal OR purebloodknightsmedal)",
        )
        .unwrap();
        let mut set = |n: &str| matches!(n, "runes_leyndell" | "outskirts" | "draconic" | "noearlymedal");
        assert!(e.eval(&mut set));
        let mut unset = |n: &str| matches!(n, "outskirts" | "draconic" | "noearlymedal");
        assert!(!e.eval(&mut unset));
    }

    #[test]
    fn and_binds_tighter() {
        let e = Expr::parse("a OR b AND c").unwrap();
        assert_eq!(
            e,
            Expr::Or(vec![Expr::Name("a".into()), Expr::And(vec![Expr::Name("b".into()), Expr::Name("c".into())])])
        );
    }
}
