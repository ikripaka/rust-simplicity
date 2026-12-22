// SPDX-License-Identifier: CC0-1.0

//! Lossless lexer

use logos::{Lexer, Logos};

use super::Token;

/// Source text that [`Token`] skips.
#[derive(Logos, Debug, Clone, PartialEq)]
pub enum TriviaToken {
    /// Spaces and tabs.
    #[regex(r"[ \t]+")]
    Whitespace,
    /// A single line break.
    #[regex(r"\r\n|\n|\r")]
    Newline,
    /// A comment, from `--` up to the line feed or the end of input.
    #[regex(r"--[^\n]*")]
    LineComment,
}

/// Lossless counterpart of [`Token`], for formatters.
///
/// The spans of consecutive tokens, errors included, cover the whole input.
#[derive(Logos, Debug, Clone, PartialEq)]
pub enum FmtToken {
    /// Whitespace, a line break or a comment.
    #[regex(r"[ \t\r\n]|--", lex_as::<TriviaToken>)]
    Trivia(TriviaToken),
    /// A token that the parser sees.
    #[regex(r"[^ \t\r\n]", lex_as::<Token>)]
    Token(Token),
}

/// Reads one whole token with the lexer of `T`.
///
/// The patterns of [`FmtToken`] only find where a token starts.
fn lex_as<'s, T>(lex: &mut Lexer<'s, FmtToken>) -> Result<T, ()>
where
    T: Logos<'s, Source = str, Extras = (), Error = ()>,
{
    let mut inner = T::lexer(&lex.source()[lex.span().start..]);
    let token = inner.next().expect("the pattern matched a token start");
    lex.bump(inner.span().end - lex.slice().len());
    token
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE_PROGRAMS: [&str; 4] = [
        include_str!("../../../simpcli/example_programs/bip340.simpl"),
        include_str!("../../../simpcli/example_programs/eq-plus-one.simpl"),
        include_str!("../../../simpcli/example_programs/fixpoint.simpl"),
        include_str!("../../../simpcli/example_programs/twowit.simpl"),
    ];

    const EDGE_CASES: [&str; 12] = [
        "",
        " \t ",
        "a := unit\r\n\r\n-- c\r\nb := iden\r",
        "--",
        "--\n--",
        "---x",
        "--x",
        "unit--x",
        "unit --x",
        "a->b - -> -",
        "0x 0b2 2^0 #{ #ab 0xAB",
        "a := é -- комментар\n🦀b",
    ];

    fn assert_lossless(source: &str) {
        let mut end = 0;
        for (_, span) in FmtToken::lexer(source).spanned() {
            assert_eq!(span.start, end, "gap or overlap in {source:?}");
            assert!(span.end > span.start, "empty span in {source:?}");
            end = span.end;
        }
        assert_eq!(end, source.len(), "input left over in {source:?}");
    }

    fn assert_same_tokens(source: &str) {
        let expected = Token::lexer(source).spanned().collect::<Vec<_>>();
        let actual = FmtToken::lexer(source)
            .spanned()
            .filter_map(|(token, span)| match token {
                Ok(FmtToken::Trivia(_)) => None,
                Ok(FmtToken::Token(token)) => Some((Ok(token), span)),
                Err(()) => Some((Err(()), span)),
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "tokens differ in {source:?}");
    }

    /// Lexes `source` into pairs of token and source text.
    fn lex(source: &str) -> Vec<(Result<FmtToken, ()>, &str)> {
        FmtToken::lexer(source)
            .spanned()
            .map(|(token, span)| (token, &source[span]))
            .collect()
    }

    fn trivia(token: TriviaToken) -> Result<FmtToken, ()> {
        Ok(FmtToken::Trivia(token))
    }

    fn token(token: Token) -> Result<FmtToken, ()> {
        Ok(FmtToken::Token(token))
    }

    #[test]
    fn spans_cover_the_input() {
        for source in EXAMPLE_PROGRAMS.into_iter().chain(EDGE_CASES) {
            assert_lossless(source);
        }
    }

    #[test]
    fn tokens_match_the_parser_lexer() {
        for source in EXAMPLE_PROGRAMS.into_iter().chain(EDGE_CASES) {
            assert_same_tokens(source);
        }
    }

    /// Every string of up to five of these characters, which covers all ways that the start of
    /// one token can run into the next one.
    #[test]
    fn short_inputs_match_the_parser_lexer() {
        const ALPHABET: [char; 12] = ['-', '>', ' ', '\r', '\n', ':', '=', '#', '0', 'x', '2', 'é'];

        let mut inputs = vec![String::new()];
        for _ in 0..5 {
            inputs = inputs
                .iter()
                .flat_map(|prefix| ALPHABET.iter().map(move |ch| format!("{prefix}{ch}")))
                .collect();
            for source in &inputs {
                assert_lossless(source);
                assert_same_tokens(source);
            }
        }
    }

    #[test]
    fn crlf_is_one_newline() {
        assert_eq!(
            lex("unit\r\n\r\n"),
            [
                (token(Token::Unit), "unit"),
                (trivia(TriviaToken::Newline), "\r\n"),
                (trivia(TriviaToken::Newline), "\r\n"),
            ]
        );
    }

    #[test]
    fn carriage_return_stays_in_the_comment() {
        assert_eq!(
            lex("-- c\r\n"),
            [
                (trivia(TriviaToken::LineComment), "-- c\r"),
                (trivia(TriviaToken::Newline), "\n"),
            ]
        );
    }

    #[test]
    fn comment_without_text() {
        assert_eq!(
            lex("--\nunit"),
            [
                (trivia(TriviaToken::LineComment), "--"),
                (trivia(TriviaToken::Newline), "\n"),
                (token(Token::Unit), "unit"),
            ]
        );
    }

    #[test]
    fn comment_at_the_end_of_input() {
        assert_eq!(
            lex("unit -- end"),
            [
                (token(Token::Unit), "unit"),
                (trivia(TriviaToken::Whitespace), " "),
                (trivia(TriviaToken::LineComment), "-- end"),
            ]
        );
    }

    #[test]
    fn dashes_inside_a_symbol_are_not_a_comment() {
        assert_eq!(
            lex("unit--x"),
            [(token(Token::Symbol("unit--x".to_owned())), "unit--x")]
        );
    }

    #[test]
    fn unexpected_characters_are_errors() {
        assert_eq!(
            lex("unit é;"),
            [
                (token(Token::Unit), "unit"),
                (trivia(TriviaToken::Whitespace), " "),
                (Err(()), "é"),
                (Err(()), ";"),
            ]
        );
    }
}
