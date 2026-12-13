//! A hand-written lexer for the supported Ruby subset.

/// A raw string part as produced by the lexer: interpolation is still source
/// code and is parsed by the parser with the surrounding local scope.
#[derive(Debug, Clone, PartialEq)]
pub enum RawStrPart {
    Lit(String),
    Interp(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Tok {
    Int(i64),
    Float(f64),
    Str(Vec<RawStrPart>),
    DynSymbol(Vec<RawStrPart>),
    Words(Vec<Vec<RawStrPart>>),
    Symbols(Vec<Vec<RawStrPart>>),
    Symbol(String),
    Ident(String),
    Const(String),
    IVar(String),
    CVar(String),
    GVar(String),
    Op(String),
    Newline,
    Eof,
}

#[derive(Debug, Clone)]
pub struct Token {
    pub tok: Tok,
    /// Whitespace (spaces/tabs/comments) appeared before this token.
    pub ws_before: bool,
    /// A newline appeared before this token.
    pub nl_before: bool,
    pub line: usize,
}

pub struct Lexer {
    chars: Vec<char>,
    i: usize,
    line: usize,
    line_start: bool,
    pending_ws: bool,
    pending_nl: bool,
    tokens: Vec<Token>,
    pending_heredocs: Vec<HeredocSpec>,
}

struct HeredocSpec {
    term: String,
    indent: bool,
    /// `<<~` squiggly heredoc: strip the common leading indentation.
    squiggly: bool,
    quote: Option<char>,
    token_index: usize,
    /// When set, the heredoc appeared inside a string interpolation. The
    /// body replaces this char range of the interp part with a string literal.
    patch: Option<InterpPatch>,
}

struct InterpPatch {
    part_index: usize,
    start: usize,
    end: usize,
}

const OPS: &[&str] = &[
    "**=", "<=>", "===", "...", "<<=", ">>=", "&&=", "||=", "!~", "=~", "=>", "->", "::", "&.",
    "..", "**", "==", "!=", "<=", ">=", "<<", ">>", "&&", "||", "+=", "-=", "*=", "/=", "%=", "&=",
    "|=", "^=", "::", "?", ":",
];

pub fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let mut lx = Lexer {
        chars: src.chars().collect(),
        i: 0,
        line: 1,
        line_start: true,
        pending_ws: false,
        pending_nl: false,
        tokens: Vec::new(),
        pending_heredocs: Vec::new(),
    };
    lx.run()?;
    Ok(lx.tokens)
}

impl Lexer {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.i).copied()
    }

    fn peek_at(&self, n: usize) -> Option<char> {
        self.chars.get(self.i + n).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.i += 1;
        if c == '\n' {
            self.line += 1;
            self.line_start = true;
        } else if !c.is_whitespace() {
            self.line_start = false;
        }
        Some(c)
    }

    fn starts_with(&self, s: &str) -> bool {
        s.chars()
            .enumerate()
            .all(|(idx, c)| self.chars.get(self.i + idx) == Some(&c))
    }

    fn emit(&mut self, tok: Tok) {
        let nl = self.pending_nl;
        let ws = self.pending_ws || nl;
        self.pending_ws = false;
        self.pending_nl = false;
        self.tokens.push(Token {
            tok,
            ws_before: ws,
            nl_before: nl,
            line: self.line,
        });
    }

    fn run(&mut self) -> Result<(), String> {
        while let Some(c) = self.peek() {
            match c {
                ' ' | '\t' | '\r' => {
                    self.pending_ws = true;
                    self.bump();
                }
                '\n' => {
                    self.bump();
                    self.pending_ws = true;
                    self.pending_nl = true;
                    let need = match self.tokens.last() {
                        None => false,
                        Some(t) => !matches!(t.tok, Tok::Newline | Tok::Eof),
                    };
                    if need {
                        self.emit(Tok::Newline);
                    }
                    self.finish_heredocs()?;
                }
                '\\' if self.peek_at(1) == Some('\n') => {
                    self.bump();
                    self.bump();
                }
                '#' => {
                    while let Some(c) = self.peek() {
                        if c == '\n' {
                            break;
                        }
                        self.bump();
                    }
                }
                '=' if self.line_start && self.starts_with("=begin") => {
                    self.skip_block_comment()?;
                }
                '\'' | '"' => {
                    let quote = c;
                    let first_pending = self.pending_heredocs.len();
                    let parts = self.lex_string(quote, quote == '"')?;
                    let token_index = self.tokens.len();
                    if quote == '\'' {
                        // Concatenate the parts; no interpolation for single quotes.
                        let mut s = String::new();
                        for p in parts {
                            if let RawStrPart::Lit(t) = p {
                                s.push_str(&t);
                            }
                        }
                        self.emit(Tok::Str(vec![RawStrPart::Lit(s)]));
                    } else {
                        self.emit(Tok::Str(parts));
                    }
                    for spec in &mut self.pending_heredocs[first_pending..] {
                        if spec.token_index == usize::MAX {
                            spec.token_index = token_index;
                        }
                    }
                }
                '0'..='9' => self.lex_number()?,
                '@' => {
                    if self.peek_at(1) == Some('@') {
                        self.bump();
                        self.bump();
                        let name = self.read_ident()?;
                        self.emit(Tok::CVar(format!("@@{name}")));
                    } else if matches!(self.peek_at(1), Some(c) if c.is_ascii_alphabetic() || c == '_')
                    {
                        self.bump();
                        let name = self.read_ident()?;
                        self.emit(Tok::IVar(format!("@{name}")));
                    } else {
                        self.bump();
                        self.emit(Tok::Op("@".into()));
                    }
                }
                '$' => {
                    self.bump();
                    let mut name = String::new();
                    if let Some(c) = self.peek() {
                        if c.is_ascii_alphanumeric() || c == '_' {
                            name.push_str(&self.read_ident()?);
                        } else {
                            name.push(self.bump().unwrap());
                        }
                    }
                    self.emit(Tok::GVar(format!("${name}")));
                }
                ':' => {
                    if self.peek_at(1) == Some(':') {
                        self.bump();
                        self.bump();
                        self.emit(Tok::Op("::".into()));
                    } else if !self.pending_ws
                        && matches!(
                            self.tokens.last().map(|t| &t.tok),
                            Some(Tok::Ident(_) | Tok::Const(_) | Tok::Str(_) | Tok::DynSymbol(_))
                        )
                    {
                        // Adjacent colon after a name is a hash/argument label.
                        self.bump();
                        self.emit(Tok::Op(":".into()));
                    } else {
                        self.lex_symbol()?;
                    }
                }
                '<' if self.is_heredoc_start() => self.lex_heredoc()?,
                '/' if self.is_regexp_start() => self.lex_regexp()?,
                '%' if self.is_percent_literal() => {
                    // `def %(other)` defines the modulo operator; don't read it
                    // as a percent string literal.
                    let in_method_name = matches!(
                        self.tokens.last().map(|t| &t.tok),
                        Some(Tok::Ident(name)) if name == "def"
                    ) || matches!(self.tokens.last().map(|t| &t.tok), Some(Tok::Op(op)) if op == ".");
                    if in_method_name {
                        self.bump();
                        self.emit(Tok::Op("%".into()));
                    } else {
                        self.lex_percent()?;
                    }
                }
                '?' if self.peek_at(1).map(|c| !c.is_whitespace()).unwrap_or(false) => {
                    // Character literal such as ?C.
                    self.bump();
                    let first = self.bump().unwrap();
                    let ch = if first == '\\' {
                        match self.bump().unwrap_or('\\') {
                            'n' => '\n',
                            't' => '\t',
                            'r' => '\r',
                            '0' => '\0',
                            's' => ' ',
                            'e' => '\u{1b}',
                            'a' => '\u{7}',
                            'b' => '\u{8}',
                            'f' => '\u{c}',
                            'v' => '\u{b}',
                            other => other,
                        }
                    } else {
                        first
                    };
                    self.emit(Tok::Str(vec![RawStrPart::Lit(ch.to_string())]));
                }
                'A'..='Z' | 'a'..='z' | '_' => {
                    let name = self.read_ident()?;
                    if name.chars().next().unwrap().is_ascii_uppercase() {
                        self.emit(Tok::Const(name));
                    } else {
                        self.emit(Tok::Ident(name));
                    }
                }
                _ => {
                    if let Some(op) = self.match_op() {
                        self.emit(Tok::Op(op));
                    } else {
                        return Err(format!(
                            "unexpected character {:?} on line {}",
                            c, self.line
                        ));
                    }
                }
            }
        }
        self.pending_ws = true;
        self.pending_nl = false;
        self.finish_heredocs()?;
        self.emit(Tok::Eof);
        Ok(())
    }

    fn skip_block_comment(&mut self) -> Result<(), String> {
        // Consume until a line that starts with =end.
        while self.peek().is_some() {
            self.line_start = true;
            // skip to end of line
            while let Some(c) = self.peek() {
                self.bump();
                if c == '\n' {
                    break;
                }
            }
            if self.line_start && self.starts_with("=end") {
                while let Some(c) = self.peek() {
                    self.bump();
                    if c == '\n' {
                        break;
                    }
                }
                self.pending_ws = true;
                return Ok(());
            }
        }
        Err("unterminated =begin comment".into())
    }

    fn is_heredoc_start(&self) -> bool {
        if !self.starts_with("<<") {
            return false;
        }
        let mut j = self.i + 2;
        if matches!(self.chars.get(j), Some('-' | '~')) {
            j += 1;
        }
        match self.chars.get(j) {
            Some('\'' | '"') => match self.chars.get(j + 1) {
                Some(c) if c.is_ascii_uppercase() || *c == '_' => true,
                // A quoted lowercase tag is still a heredoc.
                Some(c) if c.is_ascii_alphabetic() => self.heredoc_value_position(),
                _ => false,
            },
            Some(c) if c.is_ascii_uppercase() || *c == '_' => true,
            // Bare lowercase tags are only heredocs in a value position, so
            // that `a << b` and `a <<b` keep their shift meaning.
            Some(c) if c.is_ascii_alphabetic() => self.heredoc_value_position(),
            _ => false,
        }
    }

    fn heredoc_value_position(&self) -> bool {
        match self.tokens.last().map(|t| &t.tok) {
            None => true,
            Some(Tok::Newline) => true,
            Some(Tok::Op(op)) => matches!(
                op.as_str(),
                "=" | "("
                    | "["
                    | "{"
                    | ","
                    | "=>"
                    | "||"
                    | "&&"
                    | "!"
                    | "?"
                    | ":"
                    | "+="
                    | "-="
                    | "*="
                    | "/="
                    | "%="
                    | "||="
                    | "&&="
                    | "**="
                    | "&="
                    | "|="
                    | "^="
            ),
            Some(Tok::Ident(kw)) => matches!(
                kw.as_str(),
                "return"
                    | "then"
                    | "do"
                    | "else"
                    | "elsif"
                    | "when"
                    | "in"
                    | "and"
                    | "or"
                    | "not"
                    | "unless"
                    | "if"
            ),
            _ => false,
        }
    }

    fn is_regexp_start(&self) -> bool {
        if !self.starts_with("/") || self.peek_at(1) == Some('=') {
            return false;
        }
        self.regexp_value_position()
    }

    /// A `/` starts a regexp literal only where a value is expected; elsewhere
    /// it is division. The heuristic mirrors `heredoc_value_position`.
    fn regexp_value_position(&self) -> bool {
        match self.tokens.last().map(|t| &t.tok) {
            None => true,
            Some(Tok::Newline) => true,
            Some(Tok::Op(op)) => matches!(
                op.as_str(),
                "=" | "("
                    | "["
                    | "{"
                    | ","
                    | ";"
                    | "=>"
                    | "||"
                    | "&&"
                    | "!"
                    | "?"
                    | ":"
                    | "=~"
                    | "!~"
                    | "+="
                    | "-="
                    | "*="
                    | "/="
                    | "%="
                    | "||="
                    | "&&="
                    | "**="
                    | "&="
                    | "|="
                    | "^="
                    | "=="
                    | "!="
                    | "<"
                    | ">"
                    | "<="
                    | ">="
                    | "+"
                    | "-"
                    | "*"
                    | "/"
                    | "%"
                    | "**"
                    | "<<"
                    | ">>"
                    | "&"
                    | "|"
                    | "^"
                    | ".."
                    | "..."
            ),
            Some(Tok::Ident(kw)) => matches!(
                kw.as_str(),
                "return"
                    | "then"
                    | "do"
                    | "else"
                    | "elsif"
                    | "when"
                    | "in"
                    | "and"
                    | "or"
                    | "not"
                    | "unless"
                    | "if"
                    | "while"
                    | "until"
                    | "case"
                    | "rescue"
                    | "yield"
            ),
            _ => false,
        }
    }

    fn lex_regexp(&mut self) -> Result<(), String> {
        self.bump(); // opening '/'
        let mut parts: Vec<RawStrPart> = Vec::new();
        let mut cur = String::new();
        let mut in_class = false;
        loop {
            let c = self
                .peek()
                .ok_or_else(|| format!("unterminated regexp on line {}", self.line))?;
            match c {
                '\\' => {
                    cur.push(c);
                    self.bump();
                    if let Some(n) = self.peek() {
                        cur.push(n);
                        self.bump();
                    }
                }
                '[' => {
                    in_class = true;
                    cur.push(c);
                    self.bump();
                }
                ']' => {
                    in_class = false;
                    cur.push(c);
                    self.bump();
                }
                '/' if !in_class => {
                    self.bump();
                    break;
                }
                '#' if self.peek_at(1) == Some('{') => {
                    self.bump();
                    self.bump();
                    if !cur.is_empty() {
                        parts.push(RawStrPart::Lit(std::mem::take(&mut cur)));
                    }
                    let code = self.read_interpolation()?;
                    parts.push(RawStrPart::Interp(code));
                }
                _ => {
                    cur.push(c);
                    self.bump();
                }
            }
        }
        if !cur.is_empty() || parts.is_empty() {
            parts.push(RawStrPart::Lit(cur));
        }
        let mut options = 0i64;
        while let Some(c) = self.peek() {
            let bit = match c {
                'i' => 1,
                'x' => 2,
                'm' => 4,
                'o' | 'n' | 'e' | 's' | 'u' => 0,
                _ => break,
            };
            options |= bit;
            self.bump();
        }
        self.emit_regexp_tokens(parts, options);
        Ok(())
    }

    /// Desugar `/re/flags` into `Regexp.new("re", flags)`, reusing the string
    /// literal and call machinery (and its interpolation support).
    fn emit_regexp_tokens(&mut self, parts: Vec<RawStrPart>, options: i64) {
        let line = self.line;
        self.emit(Tok::Const("Regexp".into()));
        for tok in [
            Tok::Op(".".into()),
            Tok::Ident("new".into()),
            Tok::Op("(".into()),
            Tok::Str(parts),
            Tok::Op(",".into()),
            Tok::Int(options),
            Tok::Op(")".into()),
        ] {
            self.tokens.push(Token {
                tok,
                ws_before: false,
                nl_before: false,
                line,
            });
        }
    }

    fn lex_heredoc(&mut self) -> Result<(), String> {
        self.bump();
        self.bump();
        let mut indent = false;
        let mut strip_tilde = false;
        if matches!(self.peek(), Some('-' | '~')) {
            indent = true;
            strip_tilde = self.peek() == Some('~');
            self.bump();
        }
        let quote = match self.peek() {
            Some(q @ ('\'' | '"')) => {
                self.bump();
                Some(q)
            }
            _ => None,
        };
        let mut term = String::new();
        match quote {
            Some(q) => {
                while let Some(c) = self.peek() {
                    if c == q {
                        self.bump();
                        break;
                    }
                    term.push(c);
                    self.bump();
                }
            }
            None => {
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        term.push(c);
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
        }
        if term.is_empty() {
            return Err(format!("heredoc terminator missing on line {}", self.line));
        }
        let token_index = self.tokens.len();
        self.emit(Tok::Str(vec![RawStrPart::Lit(String::new())]));
        self.pending_heredocs.push(HeredocSpec {
            term,
            indent: indent || strip_tilde,
            squiggly: strip_tilde,
            quote,
            token_index,
            patch: None,
        });
        Ok(())
    }

    fn finish_heredocs(&mut self) -> Result<(), String> {
        let specs = std::mem::take(&mut self.pending_heredocs);
        for spec in specs {
            let parts = self.read_heredoc_body(&spec)?;
            match &spec.patch {
                Some(patch) => {
                    let literal = heredoc_to_literal(&parts);
                    if let Some(t) = self.tokens.get_mut(spec.token_index) {
                        patch_interp_part(&mut t.tok, patch, &literal);
                    }
                }
                None => {
                    if let Some(t) = self.tokens.get_mut(spec.token_index) {
                        t.tok = Tok::Str(parts);
                    }
                }
            }
        }
        Ok(())
    }

    fn read_heredoc_body(&mut self, spec: &HeredocSpec) -> Result<Vec<RawStrPart>, String> {
        let mut body = String::new();
        // For squiggly heredocs we need every line before we can strip the
        // common indentation, so collect them first.
        let mut lines: Vec<(String, bool)> = Vec::new();
        loop {
            if self.peek().is_none() {
                break;
            }
            let mut line = String::new();
            while let Some(c) = self.peek() {
                if c == '\n' {
                    break;
                }
                line.push(c);
                self.bump();
            }
            let check = if spec.indent {
                line.trim().to_string()
            } else {
                line.clone()
            };
            if check == spec.term {
                if self.peek() == Some('\n') {
                    self.bump();
                }
                break;
            }
            // Consume the line's newline before reading any nested heredoc so
            // that their bodies begin on the following line.
            let had_nl = self.peek() == Some('\n');
            if had_nl {
                self.bump();
            }
            let line = self.read_nested_heredocs_in_line(&line)?;
            if spec.squiggly {
                lines.push((line, had_nl));
            } else {
                body.push_str(&line);
                if had_nl {
                    body.push('\n');
                }
            }
            if !had_nl {
                break;
            }
        }
        if spec.squiggly {
            // Strip the smallest run of leading spaces found on any non-blank
            // line (tabs are not treated as indentation).
            let min = lines
                .iter()
                .filter(|(l, _)| !l.trim().is_empty())
                .map(|(l, _)| l.chars().take_while(|c| *c == ' ').count())
                .min()
                .unwrap_or(0);
            for (l, had_nl) in &lines {
                let skip = l.chars().take(min).take_while(|c| *c == ' ').count();
                body.extend(l.chars().skip(skip));
                if *had_nl {
                    body.push('\n');
                }
            }
        }
        Ok(match spec.quote {
            Some('\'') => vec![RawStrPart::Lit(body)],
            _ => split_heredoc_parts(&body)?
                .into_iter()
                .map(|p| match p {
                    RawStrPart::Lit(s) => RawStrPart::Lit(decode_escapes(&s)),
                    other => other,
                })
                .collect(),
        })
    }

    /// A heredoc body line may itself contain interpolations with nested
    /// heredocs (`#{<<TAG}`). Ruby reads each nested body immediately after the
    /// line that declares it, so consume those bodies now and splice them into
    /// the line as string literals.
    fn read_nested_heredocs_in_line(&mut self, line: &str) -> Result<String, String> {
        if !line.contains("#{") {
            return Ok(line.to_string());
        }
        let chars: Vec<char> = line.chars().collect();
        let mut out = String::new();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '#' && chars.get(i + 1) == Some(&'{') {
                out.push('#');
                out.push('{');
                i += 2;
                let mut depth = 1usize;
                let mut code = String::new();
                while i < chars.len() {
                    let c = chars[i];
                    match c {
                        '{' => {
                            depth += 1;
                            code.push(c);
                            i += 1;
                        }
                        '}' => {
                            depth -= 1;
                            i += 1;
                            if depth == 0 {
                                break;
                            }
                            code.push(c);
                        }
                        '\'' | '"' => {
                            let q = c;
                            code.push(c);
                            i += 1;
                            while i < chars.len() {
                                let x = chars[i];
                                code.push(x);
                                i += 1;
                                if x == '\\' {
                                    if i < chars.len() {
                                        code.push(chars[i]);
                                        i += 1;
                                    }
                                } else if x == q {
                                    break;
                                }
                            }
                        }
                        _ => {
                            code.push(c);
                            i += 1;
                        }
                    }
                }
                out.push_str(&self.patch_interp_heredocs(&code)?);
                out.push('}');
            } else {
                out.push(chars[i]);
                i += 1;
            }
        }
        Ok(out)
    }

    fn patch_interp_heredocs(&mut self, code: &str) -> Result<String, String> {
        let starts = interp_heredoc_starts(code);
        if starts.is_empty() {
            return Ok(code.to_string());
        }
        let chars: Vec<char> = code.chars().collect();
        let mut out = String::new();
        let mut pos = 0;
        for (start, end, term, indent, squiggly, quote) in starts {
            out.extend(chars[pos..start].iter());
            let nested = HeredocSpec {
                term,
                indent,
                squiggly,
                quote,
                token_index: usize::MAX,
                patch: None,
            };
            let parts = self.read_heredoc_body(&nested)?;
            out.push_str(&heredoc_to_literal(&parts));
            pos = end;
        }
        out.extend(chars[pos..].iter());
        Ok(out)
    }

    fn read_ident(&mut self) -> Result<String, String> {
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphanumeric() || c == '_' {
                s.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if s.is_empty() {
            return Err(format!("expected identifier on line {}", self.line));
        }
        // Method-name suffixes are part of the identifier when adjacent.
        if let Some(c) = self.peek() {
            if (c == '?' || c == '!')
                && !self
                    .chars
                    .get(self.i + 1)
                    .map(|x| *x == '=')
                    .unwrap_or(false)
            {
                s.push(c);
                self.bump();
            } else if c == '?' {
                // `!=` after an identifier is the operator, not a name suffix.
            }
        }
        Ok(s)
    }

    fn lex_number(&mut self) -> Result<(), String> {
        let start = self.i;
        if self.peek() == Some('0')
            && let Some(base_c) = self.peek_at(1)
        {
            let base = match base_c {
                'x' | 'X' => Some(16),
                'b' | 'B' => Some(2),
                'o' | 'O' => Some(8),
                'd' | 'D' => Some(10),
                _ => None,
            };
            if let Some(base) = base {
                self.bump();
                self.bump();
                let mut digits = String::new();
                while let Some(c) = self.peek() {
                    if c.is_ascii_alphanumeric() || c == '_' {
                        if c != '_' {
                            digits.push(c);
                        }
                        self.bump();
                    } else {
                        break;
                    }
                }
                if digits.is_empty() {
                    return Err(format!("malformed number on line {}", self.line));
                }
                let v = i64::from_str_radix(&digits, base)
                    .map_err(|_| format!("bad integer literal on line {}", self.line))?;
                self.emit(Tok::Int(v));
                return Ok(());
            }
        }
        let mut s = String::new();
        let mut is_float = false;
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || c == '_' {
                if c != '_' {
                    s.push(c);
                }
                self.bump();
            } else {
                break;
            }
        }
        if self.peek() == Some('.') && self.peek_at(1).map(|c| c.is_ascii_digit()).unwrap_or(false)
        {
            is_float = true;
            s.push('.');
            self.bump();
            while let Some(c) = self.peek() {
                if c.is_ascii_digit() || c == '_' {
                    if c != '_' {
                        s.push(c);
                    }
                    self.bump();
                } else {
                    break;
                }
            }
        }
        if matches!(self.peek(), Some('e' | 'E')) {
            let save = self.i;
            let mut exp = String::new();
            exp.push(self.bump().unwrap());
            if matches!(self.peek(), Some('+' | '-')) {
                exp.push(self.bump().unwrap());
            }
            let mut any = false;
            while let Some(c) = self.peek() {
                if c.is_ascii_digit() {
                    exp.push(c);
                    any = true;
                    self.bump();
                } else {
                    break;
                }
            }
            if any {
                is_float = true;
                s.push_str(&exp);
            } else {
                self.i = save;
            }
        }
        if is_float {
            let v: f64 = s
                .parse()
                .map_err(|_| format!("bad float literal on line {}", self.line))?;
            self.emit(Tok::Float(v));
        } else if s.len() > 1 && s.starts_with('0') {
            // A leading `0` (including `0_10`) spells an octal integer.
            let digits: String = s.chars().skip(1).collect();
            let v = i64::from_str_radix(&digits, 8)
                .map_err(|_| format!("bad octal literal on line {}", self.line))?;
            self.emit(Tok::Int(v));
        } else {
            let v: i64 = s
                .parse()
                .map_err(|_| format!("bad integer literal on line {}", self.line))?;
            self.emit(Tok::Int(v));
        }
        let _ = start;
        Ok(())
    }

    fn is_percent_literal(&self) -> bool {
        matches!(
            self.peek_at(1),
            Some('q' | 'Q' | 'w' | 'W' | 'i' | 'I' | 's' | '(' | '[' | '{' | '<')
        )
    }

    fn lex_percent(&mut self) -> Result<(), String> {
        self.bump(); // %
        let kind = if matches!(self.peek(), Some('q' | 'Q' | 'w' | 'W' | 'i' | 'I' | 's')) {
            self.bump().unwrap()
        } else {
            'Q'
        };
        let open = self
            .peek()
            .ok_or_else(|| format!("unterminated percent literal on line {}", self.line))?;
        self.bump();
        let close = match open {
            '(' => ')',
            '[' => ']',
            '{' => '}',
            '<' => '>',
            c => c,
        };
        let nesting = open != close;
        if matches!(kind, 'w' | 'W' | 'i' | 'I') {
            let words = self.lex_percent_words(kind, open, close, nesting)?;
            if matches!(kind, 'w' | 'W') {
                self.emit(Tok::Words(words));
            } else {
                self.emit(Tok::Symbols(words));
            }
            return Ok(());
        }
        let mut depth = 1usize;
        let mut raw = String::new();
        loop {
            let c = self.peek().ok_or_else(|| {
                format!(
                    "unterminated percent literal starting near line {}",
                    self.line
                )
            })?;
            self.bump();
            if c == '\\' {
                if let Some(n) = self.peek() {
                    self.bump();
                    if kind == 'q' && n != close && n != '\\' && !n.is_whitespace() {
                        raw.push('\\');
                    }
                    match n {
                        'n' if kind != 'q' => raw.push('\n'),
                        't' if kind != 'q' => raw.push('\t'),
                        'r' if kind != 'q' => raw.push('\r'),
                        '0' if kind != 'q' => raw.push('\0'),
                        'e' if kind != 'q' => raw.push('\u{1b}'),
                        's' if kind != 'q' => raw.push(' '),
                        other => raw.push(other),
                    }
                }
                continue;
            }
            if nesting && c == open {
                depth += 1;
                raw.push(c);
                continue;
            }
            if c == close {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                raw.push(c);
                continue;
            }
            raw.push(c);
        }
        match kind {
            'q' => self.emit(Tok::Str(vec![RawStrPart::Lit(raw)])),
            's' => self.emit(Tok::Symbol(raw)),
            _ => {
                let parts = parse_interpolated(&raw, self.line)?;
                self.emit(Tok::Str(parts));
            }
        }
        Ok(())
    }

    fn lex_percent_words(
        &mut self,
        kind: char,
        open: char,
        close: char,
        nesting: bool,
    ) -> Result<Vec<Vec<RawStrPart>>, String> {
        let upper = matches!(kind, 'W' | 'I');
        let mut words: Vec<String> = Vec::new();
        let mut cur = String::new();
        let mut started = false;
        let mut depth = 1usize;
        // Heredocs declared inside an interpolation are read when the current
        // line ends. Their bodies are spliced back in via placeholders.
        let mut pending: Vec<(String, HeredocSpec)> = Vec::new();
        let mut literals: Vec<(String, String)> = Vec::new();
        let mut next_ph = 0usize;
        loop {
            let c = self.peek().ok_or_else(|| {
                format!(
                    "unterminated percent literal starting near line {}",
                    self.line
                )
            })?;
            if nesting && c == open {
                self.bump();
                depth += 1;
                cur.push(c);
                started = true;
                continue;
            }
            if c == close {
                self.bump();
                depth -= 1;
                if depth == 0 {
                    break;
                }
                cur.push(c);
                started = true;
                continue;
            }
            if c.is_whitespace() {
                self.bump();
                if started {
                    words.push(std::mem::take(&mut cur));
                    started = false;
                }
                if c == '\n' && !pending.is_empty() {
                    for (ph, spec) in std::mem::take(&mut pending) {
                        let parts = self.read_heredoc_body(&spec)?;
                        literals.push((ph, heredoc_to_literal(&parts)));
                    }
                }
                continue;
            }
            if c == '\\' {
                self.bump();
                let n = match self.peek() {
                    Some(n) => n,
                    None => break,
                };
                self.bump();
                if upper {
                    match n {
                        'n' => cur.push('\n'),
                        't' => cur.push('\t'),
                        'r' => cur.push('\r'),
                        '0' => cur.push('\0'),
                        'e' => cur.push('\u{1b}'),
                        's' => cur.push(' '),
                        other => cur.push(other),
                    }
                } else if n == close || n == open || n == '\\' || n.is_whitespace() {
                    cur.push(n);
                } else {
                    cur.push('\\');
                    cur.push(n);
                }
                started = true;
                continue;
            }
            if upper && c == '#' && self.peek_at(1) == Some('{') {
                self.bump();
                self.bump();
                let mut code = String::new();
                let mut d = 1usize;
                while let Some(x) = self.peek() {
                    self.bump();
                    if x == '{' {
                        d += 1;
                        code.push(x);
                    } else if x == '}' {
                        d -= 1;
                        if d == 0 {
                            break;
                        }
                        code.push(x);
                    } else {
                        code.push(x);
                    }
                }
                // Pull any heredoc bodies out of the interpolation and leave
                // a placeholder to be filled once the bodies are read.
                let chars: Vec<char> = code.chars().collect();
                let mut patched = String::new();
                let mut pos = 0;
                for (start, end, term, indent, squiggly, quote) in interp_heredoc_starts(&code) {
                    patched.extend(chars[pos..start].iter());
                    let ph = format!("\u{e000}{next_ph}\u{e000}");
                    next_ph += 1;
                    pending.push((
                        ph.clone(),
                        HeredocSpec {
                            term,
                            indent,
                            squiggly,
                            quote,
                            token_index: usize::MAX,
                            patch: None,
                        },
                    ));
                    patched.push_str(&ph);
                    pos = end;
                }
                patched.extend(chars[pos..].iter());
                cur.push_str("#{");
                cur.push_str(&patched);
                cur.push('}');
                started = true;
                continue;
            }
            cur.push(c);
            self.bump();
            started = true;
        }
        if started {
            words.push(cur);
        }
        let mut out = Vec::with_capacity(words.len());
        for w in words {
            if upper {
                let mut parts = parse_interpolated(&w, self.line)?;
                if !literals.is_empty() {
                    for part in &mut parts {
                        if let RawStrPart::Interp(code) = part {
                            for (ph, lit) in &literals {
                                if code.contains(ph.as_str()) {
                                    *code = code.replace(ph.as_str(), lit);
                                }
                            }
                        }
                    }
                }
                out.push(parts);
            } else {
                out.push(vec![RawStrPart::Lit(w)]);
            }
        }
        Ok(out)
    }

    fn lex_symbol(&mut self) -> Result<(), String> {
        self.bump(); // :
        // A colon followed by whitespace, a newline, or a closing delimiter is
        // a label / ternary colon, not a symbol literal.
        match self.peek() {
            None | Some(' ' | '\t' | '\r' | '\n' | ',' | ')' | ']' | '}' | ';') => {
                self.emit(Tok::Op(":".into()));
                return Ok(());
            }
            _ => {}
        }
        if matches!(self.peek(), Some('\'' | '"')) {
            let quote = self.peek().unwrap();
            let first_pending = self.pending_heredocs.len();
            let parts = self.lex_string(quote, quote == '"')?;
            let token_index = self.tokens.len();
            if parts.iter().any(|p| matches!(p, RawStrPart::Interp(_))) {
                self.emit(Tok::DynSymbol(parts));
                for spec in &mut self.pending_heredocs[first_pending..] {
                    if spec.token_index == usize::MAX {
                        spec.token_index = token_index;
                    }
                }
                return Ok(());
            }
            let mut s = String::new();
            for p in parts {
                match p {
                    RawStrPart::Lit(t) => s.push_str(&t),
                    RawStrPart::Interp(_) => unreachable!(),
                }
            }
            self.emit(Tok::Symbol(s));
            return Ok(());
        }
        if matches!(self.peek(), Some('@' | '$')) {
            let prefix = self.bump().unwrap();
            let mut s = String::new();
            s.push(prefix);
            while let Some(c) = self.peek() {
                if c.is_ascii_alphanumeric() || c == '_' {
                    s.push(c);
                    self.bump();
                } else {
                    break;
                }
            }
            self.emit(Tok::Symbol(s));
            return Ok(());
        }
        if matches!(self.peek(), Some(c) if c.is_ascii_alphabetic() || c == '_') {
            let mut name = self.read_ident()?;
            if self.peek() == Some('=') && self.peek_at(1) != Some('=') {
                self.bump();
                name.push('=');
            }
            self.emit(Tok::Symbol(name));
            return Ok(());
        }
        // Operator symbols such as :+, :[]=, :<=>, :!
        let ops = [
            "[]=", "[]", "<=>", "===", "==", "=~", "!~", "<<", ">>", "<=", ">=", "+@", "-@", "**",
            "!", "~", "+", "-", "*", "/", "%", "<", ">", "&", "|", "^", "`",
        ];
        for op in ops {
            if self.starts_with(op) {
                for _ in 0..op.chars().count() {
                    self.bump();
                }
                self.emit(Tok::Symbol(op.to_string()));
                return Ok(());
            }
        }
        Err(format!("malformed symbol literal on line {}", self.line))
    }

    fn lex_string(&mut self, quote: char, interpolate: bool) -> Result<Vec<RawStrPart>, String> {
        self.bump(); // opening quote
        let mut parts: Vec<RawStrPart> = Vec::new();
        let mut cur = String::new();
        loop {
            let c = self
                .peek()
                .ok_or_else(|| format!("unterminated string starting before line {}", self.line))?;
            if c == quote {
                self.bump();
                break;
            }
            if c == '\\' {
                self.bump();
                let n = self
                    .peek()
                    .ok_or_else(|| format!("unterminated escape on line {}", self.line))?;
                self.bump();
                if !interpolate {
                    match n {
                        '\\' => cur.push('\\'),
                        '\'' => cur.push('\''),
                        other => {
                            cur.push('\\');
                            cur.push(other);
                        }
                    }
                    continue;
                }
                match n {
                    'n' => cur.push('\n'),
                    't' => cur.push('\t'),
                    'r' => cur.push('\r'),
                    '0' => cur.push('\0'),
                    'a' => cur.push('\u{7}'),
                    'b' => cur.push('\u{8}'),
                    'e' => cur.push('\u{1b}'),
                    'f' => cur.push('\u{c}'),
                    's' => cur.push(' '),
                    'v' => cur.push('\u{b}'),
                    'x' => {
                        let mut hex = String::new();
                        for _ in 0..2 {
                            if let Some(h) = self.peek()
                                && h.is_ascii_hexdigit()
                            {
                                hex.push(h);
                                self.bump();
                            }
                        }
                        if let Ok(v) = u8::from_str_radix(&hex, 16) {
                            if v < 0x80 {
                                cur.push(v as char);
                            } else {
                                // Raw byte (Ruby strings are byte strings). The
                                // private-use char survives concatenation and is
                                // decoded back to a byte when the literal is built.
                                cur.push(char::from_u32(0xE000 + v as u32).unwrap());
                            }
                        }
                    }
                    'u' => {
                        let mut hex = String::new();
                        if self.peek() == Some('{') {
                            self.bump();
                            while let Some(h) = self.peek() {
                                if h == '}' {
                                    self.bump();
                                    break;
                                }
                                if h.is_ascii_hexdigit() {
                                    hex.push(h);
                                }
                                self.bump();
                            }
                        } else {
                            for _ in 0..4 {
                                if let Some(h) = self.peek()
                                    && h.is_ascii_hexdigit()
                                {
                                    hex.push(h);
                                    self.bump();
                                }
                            }
                        }
                        if let Ok(v) = u32::from_str_radix(&hex, 16)
                            && let Some(ch) = char::from_u32(v)
                        {
                            cur.push(ch);
                        }
                    }
                    '\n' => {}
                    other => cur.push(other),
                }
                continue;
            }
            if interpolate && c == '#' && self.peek_at(1) == Some('{') {
                self.bump();
                self.bump();
                if !cur.is_empty() {
                    parts.push(RawStrPart::Lit(std::mem::take(&mut cur)));
                }
                let code = self.read_interpolation()?;
                let part_index = parts.len();
                for (start, end, term, indent, squiggly, quote) in interp_heredoc_starts(&code) {
                    self.pending_heredocs.push(HeredocSpec {
                        term,
                        indent,
                        squiggly,
                        quote,
                        token_index: usize::MAX,
                        patch: Some(InterpPatch {
                            part_index,
                            start,
                            end,
                        }),
                    });
                }
                parts.push(RawStrPart::Interp(code));
                continue;
            }
            cur.push(c);
            self.bump();
        }
        if !cur.is_empty() || parts.is_empty() {
            parts.push(RawStrPart::Lit(cur));
        }
        Ok(parts)
    }

    fn read_interpolation(&mut self) -> Result<String, String> {
        let mut depth = 1usize;
        let mut code = String::new();
        loop {
            let c = self
                .peek()
                .ok_or_else(|| format!("unterminated interpolation on line {}", self.line))?;
            match c {
                '{' => {
                    depth += 1;
                    code.push(c);
                    self.bump();
                }
                '}' => {
                    depth -= 1;
                    self.bump();
                    if depth == 0 {
                        break;
                    }
                    code.push(c);
                }
                '\'' | '"' => {
                    let quote = c;
                    code.push(c);
                    self.bump();
                    while let Some(x) = self.peek() {
                        code.push(x);
                        self.bump();
                        if x == '\\' {
                            if let Some(y) = self.peek() {
                                code.push(y);
                                self.bump();
                            }
                        } else if x == quote {
                            break;
                        }
                    }
                }
                _ => {
                    code.push(c);
                    self.bump();
                }
            }
        }
        Ok(code)
    }
}

fn heredoc_to_literal(parts: &[RawStrPart]) -> String {
    let mut out = String::from("\"");
    for part in parts {
        match part {
            RawStrPart::Lit(s) => {
                for ch in s.chars() {
                    match ch {
                        '\\' => out.push_str("\\\\"),
                        '"' => out.push_str("\\\""),
                        '\n' => out.push_str("\\n"),
                        '\r' => out.push_str("\\r"),
                        '\t' => out.push_str("\\t"),
                        other => out.push(other),
                    }
                }
            }
            RawStrPart::Interp(code) => {
                out.push_str("#{");
                out.push_str(code);
                out.push('}');
            }
        }
    }
    out.push('"');
    out
}

fn patch_interp_part(tok: &mut Tok, patch: &InterpPatch, literal: &str) {
    let parts = match tok {
        Tok::Str(parts) | Tok::DynSymbol(parts) => parts,
        _ => return,
    };
    if let Some(RawStrPart::Interp(code)) = parts.get_mut(patch.part_index) {
        let chars: Vec<char> = code.chars().collect();
        if patch.start <= patch.end && patch.end <= chars.len() {
            let mut new_code: String = chars[..patch.start].iter().collect();
            new_code.push_str(literal);
            new_code.extend(chars[patch.end..].iter());
            *code = new_code;
        }
    }
}

/// Find heredoc tags inside interpolation source such as `#{<<TAG}`.
/// Returns `(start, end, term, indent, squiggly, quote)` where `start..end` is
/// the char range to replace with the heredoc body.
fn interp_heredoc_starts(code: &str) -> Vec<(usize, usize, String, bool, bool, Option<char>)> {
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < chars.len() {
        if chars[i] == '<' && chars[i + 1] == '<' {
            let mut j = i + 2;
            let mut indent = false;
            let mut squiggly = false;
            if matches!(chars.get(j), Some('-' | '~')) {
                indent = true;
                squiggly = chars.get(j) == Some(&'~');
                j += 1;
            }
            let quote = match chars.get(j) {
                Some(&q @ ('\'' | '"')) => {
                    j += 1;
                    Some(q)
                }
                _ => None,
            };
            let start = j;
            let tag_ok = match chars.get(j) {
                Some(c) => c.is_ascii_uppercase() || *c == '_' || quote.is_some(),
                None => false,
            };
            if tag_ok {
                while let Some(c) = chars.get(j) {
                    if c.is_ascii_alphanumeric() || *c == '_' {
                        j += 1;
                    } else {
                        break;
                    }
                }
                if j > start {
                    let term: String = chars[start..j].iter().collect();
                    if let Some(q) = quote
                        && chars.get(j) == Some(&q)
                    {
                        j += 1;
                    }
                    out.push((i, j, term, indent, squiggly, quote));
                    i = j;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

fn decode_escapes(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            let n = chars[i + 1];
            i += 2;
            match n {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                '0' => out.push('\0'),
                'a' => out.push('\u{7}'),
                'b' => out.push('\u{8}'),
                'e' => out.push('\u{1b}'),
                'f' => out.push('\u{c}'),
                's' => out.push(' '),
                'v' => out.push('\u{b}'),
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                '\'' => out.push('\''),
                '\n' => {}
                'x' => {
                    let mut hex = String::new();
                    while i < chars.len() && hex.len() < 2 && chars[i].is_ascii_hexdigit() {
                        hex.push(chars[i]);
                        i += 1;
                    }
                    if let Ok(v) = u8::from_str_radix(&hex, 16) {
                        if v < 0x80 {
                            out.push(v as char);
                        } else {
                            out.push(char::from_u32(0xE000 + v as u32).unwrap());
                        }
                    }
                }
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

fn split_heredoc_parts(raw: &str) -> Result<Vec<RawStrPart>, String> {
    let chars: Vec<char> = raw.chars().collect();
    let mut i = 0;
    let mut cur = String::new();
    let mut parts = Vec::new();
    while i < chars.len() {
        let c = chars[i];
        if c == '#' && chars.get(i + 1) == Some(&'{') {
            if !cur.is_empty() {
                parts.push(RawStrPart::Lit(std::mem::take(&mut cur)));
            }
            i += 2;
            let mut depth = 1usize;
            let mut code = String::new();
            while i < chars.len() {
                let c = chars[i];
                match c {
                    '{' => {
                        depth += 1;
                        code.push(c);
                        i += 1;
                    }
                    '}' => {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            break;
                        }
                        code.push(c);
                    }
                    '\'' | '"' => {
                        let q = c;
                        code.push(c);
                        i += 1;
                        while i < chars.len() {
                            let x = chars[i];
                            code.push(x);
                            i += 1;
                            if x == '\\' {
                                if i < chars.len() {
                                    code.push(chars[i]);
                                    i += 1;
                                }
                            } else if x == q {
                                break;
                            }
                        }
                    }
                    _ => {
                        code.push(c);
                        i += 1;
                    }
                }
            }
            parts.push(RawStrPart::Interp(code));
        } else {
            cur.push(c);
            i += 1;
        }
    }
    if !cur.is_empty() || parts.is_empty() {
        parts.push(RawStrPart::Lit(cur));
    }
    Ok(parts)
}

fn parse_interpolated(raw: &str, line: usize) -> Result<Vec<RawStrPart>, String> {
    // Tokenize the contents as if it were a double-quoted string. Reusing the
    // lexer keeps escape handling consistent.
    let mut chars = Vec::new();
    chars.push('"');
    for c in raw.chars() {
        if c == '"' || c == '\\' {
            chars.push('\\');
        }
        chars.push(c);
    }
    chars.push('"');
    let src: String = chars.into_iter().collect();
    let mut lx = Lexer {
        chars: src.chars().collect(),
        i: 0,
        line,
        line_start: false,
        pending_ws: false,
        pending_nl: false,
        tokens: Vec::new(),
        pending_heredocs: Vec::new(),
    };
    lx.run()?;
    match lx.tokens.into_iter().next().map(|t| t.tok) {
        Some(Tok::Str(parts)) => Ok(parts),
        _ => Err("internal percent literal parsing error".into()),
    }
}

impl Lexer {
    fn match_op(&mut self) -> Option<String> {
        for op in OPS {
            if self.starts_with(op) {
                // `..` must not swallow the decimal point of a float (already
                // handled by number lexing).
                for _ in 0..op.chars().count() {
                    self.bump();
                }
                return Some((*op).to_string());
            }
        }
        let c = self.peek()?;
        let singles = "+-*/%=<>!&|^~.,;()[]{}";
        if singles.contains(c) {
            self.bump();
            return Some(c.to_string());
        }
        None
    }
}
