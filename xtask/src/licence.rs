// SPDX-License-Identifier: Apache-2.0
//! Dependency licence policy.
//!
//! Every dependency must carry an SPDX licence expression that can be satisfied
//! using only the licences below. They are permissive and compatible with both
//! AGPL-3.0-or-later (the reference node) and Apache-2.0 (reusable libraries),
//! the licences approved in OD-01. A new licence is added only by a reviewed
//! change to this list.

pub const ALLOWED: &[&str] = &[
    "0BSD",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "ISC",
    "MIT",
    "MIT-0",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "Zlib",
];

pub const ALLOWED_EXCEPTIONS: &[&str] = &["LLVM-exception"];

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Open,
    Close,
    And,
    Or,
    With,
    Id(String),
}

fn tokens(expression: &str) -> Vec<Token> {
    // Old crates use '/' to mean OR.
    let spaced = expression
        .replace('(', " ( ")
        .replace(')', " ) ")
        .replace('/', " OR ");
    spaced
        .split_whitespace()
        .map(|word| match word {
            "(" => Token::Open,
            ")" => Token::Close,
            "AND" => Token::And,
            "OR" => Token::Or,
            "WITH" => Token::With,
            other => Token::Id(other.to_string()),
        })
        .collect()
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    // or := and ('OR' and)*
    fn or(&mut self) -> Result<bool, String> {
        let mut value = self.and()?;
        while self.peek() == Some(&Token::Or) {
            self.next();
            let right = self.and()?;
            value = value || right;
        }
        Ok(value)
    }

    // and := with ('AND' with)*
    fn and(&mut self) -> Result<bool, String> {
        let mut value = self.with()?;
        while self.peek() == Some(&Token::And) {
            self.next();
            let right = self.with()?;
            value = value && right;
        }
        Ok(value)
    }

    // with := primary ('WITH' id)?
    fn with(&mut self) -> Result<bool, String> {
        let value = self.primary()?;
        if self.peek() == Some(&Token::With) {
            self.next();
            match self.next() {
                Some(Token::Id(exception)) => {
                    return Ok(value && ALLOWED_EXCEPTIONS.contains(&exception.as_str()));
                }
                _ => return Err("WITH must be followed by an exception".into()),
            }
        }
        Ok(value)
    }

    // primary := id | '(' or ')'
    fn primary(&mut self) -> Result<bool, String> {
        match self.next() {
            Some(Token::Id(id)) => Ok(ALLOWED.contains(&id.as_str())),
            Some(Token::Open) => {
                let value = self.or()?;
                match self.next() {
                    Some(Token::Close) => Ok(value),
                    _ => Err("missing ')'".into()),
                }
            }
            _ => Err("expected a licence identifier".into()),
        }
    }
}

/// Whether the expression can be satisfied with allowed licences only.
pub fn allowed(expression: &str) -> Result<bool, String> {
    let mut parser = Parser {
        tokens: tokens(expression),
        at: 0,
    };
    let value = parser.or()?;
    if parser.at != parser.tokens.len() {
        return Err(format!("unexpected text in '{expression}'"));
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_and_compound_expressions() {
        assert!(allowed("MIT").unwrap());
        assert!(allowed("MIT OR Apache-2.0").unwrap());
        assert!(allowed("Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT").unwrap());
        assert!(allowed("(MIT OR Apache-2.0) AND Unicode-3.0").unwrap());
        assert!(allowed("MIT/Apache-2.0").unwrap());
    }

    #[test]
    fn copyleft_or_unknown_licences_are_not_allowed_alone() {
        assert!(!allowed("GPL-3.0-only").unwrap());
        assert!(!allowed("MIT AND GPL-2.0-or-later").unwrap());
        assert!(allowed("GPL-2.0-or-later OR MIT").unwrap());
        assert!(!allowed("Apache-2.0 WITH Some-exception").unwrap());
    }

    #[test]
    fn malformed_expressions_are_errors() {
        assert!(allowed("").is_err());
        assert!(allowed("(MIT").is_err());
        assert!(allowed("MIT Apache-2.0").is_err());
        assert!(allowed("MIT WITH").is_err());
    }
}
