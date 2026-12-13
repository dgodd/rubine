//! Recursive-descent / Pratt parser for the supported Ruby subset.

use std::collections::HashSet;
use std::rc::Rc;

use crate::ast::*;
use crate::lexer::{RawStrPart, Tok, Token, tokenize};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    scopes: Vec<HashSet<String>>,
    disallow_do: usize,
    no_assign: bool,
    no_bar: bool,
    no_colon_colon: bool,
}

pub fn parse_program(src: &str) -> Result<Vec<Node>, String> {
    let tokens = tokenize(src)?;
    let mut p = Parser {
        tokens,
        pos: 0,
        scopes: vec![HashSet::new()],
        disallow_do: 0,
        no_assign: false,
        no_bar: false,
        no_colon_colon: false,
    };
    p.parse_program()
}

impl Parser {
    /// Parse an isolated snippet (string interpolation, `%` literal, ...) in
    /// the given local scope. Also returns the locals the snippet itself
    /// declared at its top level, so the caller can make assignments such as
    /// `"#{x = 1}"` visible to the surrounding scope.
    fn sub(src: &str, locals: HashSet<String>) -> Result<(Vec<Node>, HashSet<String>), String> {
        let tokens = tokenize(src)?;
        let mut p = Parser {
            tokens,
            pos: 0,
            scopes: vec![locals.clone()],
            disallow_do: 0,
            no_assign: false,
            no_bar: false,
            no_colon_colon: false,
        };
        let nodes = p.parse_program()?;
        let mut declared = HashSet::new();
        if let Some(base) = p.scopes.first() {
            for name in base {
                if !locals.contains(name) {
                    declared.insert(name.clone());
                }
            }
        }
        Ok((nodes, declared))
    }

    /// Run `sub` and declare any locals it introduced in the current scope.
    fn parse_interp(&mut self, code: &str) -> Result<Vec<Node>, String> {
        let (nodes, declared) = Parser::sub(code, self.flat_locals())?;
        for name in declared {
            self.declare(&name);
        }
        Ok(nodes)
    }

    fn flat_locals(&self) -> HashSet<String> {
        let mut s = HashSet::new();
        for scope in &self.scopes {
            for k in scope {
                s.insert(k.clone());
            }
        }
        s
    }

    fn declare(&mut self, name: &str) {
        if let Some(s) = self.scopes.last_mut() {
            s.insert(name.to_string());
        }
    }

    fn is_local(&self, name: &str) -> bool {
        self.scopes.iter().rev().any(|s| s.contains(name))
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashSet::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn cur(&self) -> &Tok {
        &self.tokens[self.pos].tok
    }

    fn cur_tok(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_tok(&self, n: usize) -> &Tok {
        let i = (self.pos + n).min(self.tokens.len() - 1);
        &self.tokens[i].tok
    }

    fn peek_token(&self, n: usize) -> &Token {
        let i = (self.pos + n).min(self.tokens.len() - 1);
        &self.tokens[i]
    }

    fn advance(&mut self) -> Tok {
        let t = self.tokens[self.pos].tok.clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        t
    }

    fn at_eof(&self) -> bool {
        matches!(self.cur(), Tok::Eof)
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(self.cur(), Tok::Op(o) if o == op)
    }

    fn peek_op(&self, n: usize, op: &str) -> bool {
        matches!(self.peek_tok(n), Tok::Op(o) if o == op)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if self.is_op(op) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect_op(&mut self, op: &str) -> Result<(), String> {
        if self.eat_op(op) {
            Ok(())
        } else {
            Err(self.err(format!("expected {op:?}")))
        }
    }

    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.cur(), Tok::Ident(s) if s == kw)
    }

    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect_kw(&mut self, kw: &str) -> Result<(), String> {
        if self.eat_kw(kw) {
            Ok(())
        } else {
            Err(self.err(format!("expected keyword {kw:?}")))
        }
    }

    fn err(&self, msg: impl Into<String>) -> String {
        format!("{} (line {})", msg.into(), self.cur_tok().line)
    }

    fn skip_newlines(&mut self) {
        while matches!(self.cur(), Tok::Newline) {
            self.advance();
        }
    }

    fn skip_separators(&mut self) {
        while matches!(self.cur(), Tok::Newline) || self.is_op(";") {
            self.advance();
        }
    }

    fn parse_program(&mut self) -> Result<Vec<Node>, String> {
        self.skip_separators();
        let mut body = Vec::new();
        while !self.at_eof() {
            body.push(self.parse_statement()?);
            if !self.at_eof() && !matches!(self.cur(), Tok::Newline) && !self.is_op(";") {
                return Err(self.err(format!("unexpected token {:?}", self.cur())));
            }
            self.skip_separators();
        }
        Ok(body)
    }

    fn at_body_end(&self, kws: &[&str], brace: bool) -> bool {
        if self.at_eof() {
            return true;
        }
        if brace && self.is_op("}") {
            return true;
        }
        if let Tok::Ident(s) = self.cur()
            && kws.iter().any(|k| k == s)
        {
            return true;
        }
        false
    }

    fn parse_body(&mut self, kws: &[&str], brace: bool) -> Result<Vec<Node>, String> {
        let mut body = Vec::new();
        self.skip_separators();
        while !self.at_body_end(kws, brace) {
            body.push(self.parse_statement()?);
            self.skip_separators();
        }
        Ok(body)
    }

    // ----- statements -----------------------------------------------------

    fn parse_statement(&mut self) -> Result<Node, String> {
        let mut node = self.parse_core_statement()?;

        // `and` / `or` have lower precedence than assignment.
        loop {
            if self.eat_kw("and") {
                self.skip_newlines();
                let rhs = self.parse_expr(0)?;
                node = Node::And(Box::new(node), Box::new(rhs));
            } else if self.eat_kw("or") {
                self.skip_newlines();
                let rhs = self.parse_expr(0)?;
                node = Node::Or(Box::new(node), Box::new(rhs));
            } else {
                break;
            }
        }

        // Statement modifiers.
        loop {
            if self.eat_kw("if") {
                let cond = self.parse_condition()?;
                node = Node::If(Box::new(cond), vec![node], Vec::new());
            } else if self.eat_kw("unless") {
                let cond = self.parse_condition()?;
                node = Node::If(Box::new(cond), Vec::new(), vec![node]);
            } else if self.eat_kw("while") {
                let cond = self.parse_condition()?;
                node = Node::While {
                    cond: Box::new(cond),
                    body: vec![node],
                    until: false,
                };
            } else if self.eat_kw("until") {
                let cond = self.parse_condition()?;
                node = Node::While {
                    cond: Box::new(cond),
                    body: vec![node],
                    until: true,
                };
            } else if self.eat_kw("rescue") {
                let fallback = self.parse_expr(0)?;
                node = Node::Begin {
                    body: vec![node],
                    rescues: vec![Rescue {
                        classes: Vec::new(),
                        var: None,
                        body: vec![fallback],
                    }],
                    else_body: Vec::new(),
                    ensure: Vec::new(),
                };
            } else {
                break;
            }
        }

        Ok(node)
    }

    /// Apply a trailing `rescue` modifier to an expression (used for an
    /// assignment's right-hand side, where `rescue` binds tighter than `=`).
    fn maybe_rescue_modifier(&mut self, node: Node) -> Result<Node, String> {
        if self.eat_kw("rescue") {
            let fallback = self.parse_expr(0)?;
            Ok(Node::Begin {
                body: vec![node],
                rescues: vec![Rescue {
                    classes: Vec::new(),
                    var: None,
                    body: vec![fallback],
                }],
                else_body: Vec::new(),
                ensure: Vec::new(),
            })
        } else {
            Ok(node)
        }
    }

    fn parse_core_statement(&mut self) -> Result<Node, String> {
        if self.is_kw("def") {
            return self.parse_def();
        }
        if self.is_kw("class") {
            return self.parse_class(false);
        }
        if self.is_kw("module") {
            return self.parse_class(true);
        }
        if self.is_kw("begin") {
            return self.parse_begin();
        }
        if self.is_kw("if") {
            return self.parse_if();
        }
        if self.is_kw("unless") {
            return self.parse_unless();
        }
        if self.is_kw("case") {
            return self.parse_case();
        }
        if self.is_kw("while") {
            return self.parse_while(false);
        }
        if self.is_kw("until") {
            return self.parse_while(true);
        }
        if self.is_kw("for") {
            return self.parse_for();
        }
        if self.is_kw("return") {
            self.advance();
            let v = self.parse_jump_value()?;
            return Ok(Node::Return(v.map(Box::new)));
        }
        if self.is_kw("break") {
            self.advance();
            let v = self.parse_jump_value()?;
            return Ok(Node::Break(v.map(Box::new)));
        }
        if self.is_kw("next") {
            self.advance();
            let v = self.parse_jump_value()?;
            return Ok(Node::Next(v.map(Box::new)));
        }
        if self.is_kw("redo") {
            self.advance();
            return Ok(Node::Redo);
        }
        if self.is_kw("retry") {
            self.advance();
            return Ok(Node::Retry);
        }
        if self.is_kw("alias") {
            self.advance();
            let a = self.parse_method_name()?;
            let b = self.parse_method_name()?;
            return Ok(Node::Alias(a, b));
        }
        if self.is_kw("undef") {
            self.advance();
            let mut names = Vec::new();
            loop {
                names.push(self.parse_method_name()?);
                if self.eat_op(",") {
                    self.skip_newlines();
                    continue;
                }
                break;
            }
            return Ok(Node::Undef(names));
        }

        self.parse_expr_statement()
    }

    fn at_statement_end(&self) -> bool {
        self.at_eof() || matches!(self.cur(), Tok::Newline) || self.is_op(";") || self.is_op("}")
    }

    fn parse_jump_value(&mut self) -> Result<Option<Node>, String> {
        if self.at_statement_end() || self.is_op(")") || self.is_op("]") {
            return Ok(None);
        }
        if matches!(self.cur(), Tok::Ident(kw) if matches!(kw.as_str(), "if"|"unless"|"while"|"until"|"rescue"|"and"|"or"|"do"|"end"))
        {
            return Ok(None);
        }
        let mut items = vec![self.parse_expr(0)?];
        while self.eat_op(",") {
            self.skip_newlines();
            if self.eat_op("*") {
                items.push(Node::UnOp("*".into(), Box::new(self.parse_expr(0)?)));
            } else {
                items.push(self.parse_expr(0)?);
            }
        }
        if items.len() == 1 {
            Ok(Some(items.pop().unwrap()))
        } else {
            Ok(Some(Node::Array(items.into_iter().map(Arg::Pos).collect())))
        }
    }

    fn parse_expr_statement(&mut self) -> Result<Node, String> {
        let first = self.parse_expr(0)?;
        if self.is_op(",") {
            let mut items = vec![first];
            while self.eat_op(",") {
                self.skip_newlines();
                if self.eat_op("*") {
                    items.push(Node::UnOp("*".into(), Box::new(self.parse_expr(0)?)));
                } else {
                    let prev = self.no_assign;
                    self.no_assign = true;
                    let e = self.parse_expr(0);
                    self.no_assign = prev;
                    items.push(e?);
                }
            }
            if !self.eat_op("=") {
                return Err(self.err("expected assignment after expression list"));
            }
            self.skip_newlines();
            // Declare locals before parsing the right-hand side.
            let mut targets = Vec::with_capacity(items.len());
            for item in items {
                targets.push(self.expr_to_target(item)?);
            }
            let rhs = self.parse_rhs_list()?;
            return Ok(Node::MultiAsgn(targets, Some(Box::new(rhs))));
        }
        Ok(first)
    }

    fn parse_rhs_list(&mut self) -> Result<Node, String> {
        let mut items = Vec::new();
        loop {
            if self.eat_op("*") {
                items.push(Arg::Splat(self.parse_expr(0)?));
            } else {
                items.push(Arg::Pos(self.parse_expr(0)?));
            }
            if self.eat_op(",") {
                self.skip_newlines();
                continue;
            }
            break;
        }
        if items.len() == 1 {
            match items.pop().unwrap() {
                Arg::Pos(n) => Ok(n),
                Arg::Splat(n) => Ok(Node::UnOp("*".into(), Box::new(n))),
                _ => unreachable!(),
            }
        } else {
            Ok(Node::Array(items))
        }
    }

    fn expr_to_target(&mut self, node: Node) -> Result<Target, String> {
        match node {
            Node::Var(k, name) => Ok(Target::Var(k, name)),
            Node::Const(scope, name) => Ok(Target::Const(scope, name)),
            Node::UnOp(op, inner) if op == "*" => {
                Ok(Target::Splat(Box::new(self.expr_to_target(*inner)?)))
            }
            Node::Call {
                recv: Some(r),
                name,
                args,
                block: None,
                ..
            } if args.is_empty() => Ok(Target::Attr(r, name)),
            Node::Index(r, idx) => {
                let mut args = Vec::new();
                for a in idx {
                    match a {
                        Arg::Pos(n) => args.push(n),
                        Arg::Splat(_) | Arg::BlockPass(_) => {
                            return Err(self.err("splat not allowed in index assignment"));
                        }
                    }
                }
                Ok(Target::Index(r, args))
            }
            Node::Call {
                recv: None,
                name,
                args,
                block: None,
                ..
            } if args.is_empty() => {
                self.declare(&name);
                Ok(Target::Var(VarKind::Local, name))
            }
            _ => Err(self.err("invalid assignment target")),
        }
    }

    // ----- keyword constructs --------------------------------------------

    fn parse_condition(&mut self) -> Result<Node, String> {
        let mut node = self.parse_expr(0)?;
        loop {
            if self.eat_kw("and") {
                self.skip_newlines();
                let rhs = self.parse_expr(0)?;
                node = Node::And(Box::new(node), Box::new(rhs));
            } else if self.eat_kw("or") {
                self.skip_newlines();
                let rhs = self.parse_expr(0)?;
                node = Node::Or(Box::new(node), Box::new(rhs));
            } else {
                break;
            }
        }
        Ok(node)
    }

    fn parse_if(&mut self) -> Result<Node, String> {
        self.expect_kw("if")?;
        let mut branches: Vec<(Node, Vec<Node>)> = Vec::new();
        let mut else_body = Vec::new();
        let mut cond = self.parse_condition()?;
        loop {
            self.eat_kw("then");
            self.skip_newlines();
            let body = self.parse_body(&["elsif", "else", "end"], false)?;
            branches.push((cond, body));
            if self.eat_kw("elsif") {
                cond = self.parse_condition()?;
                continue;
            }
            if self.eat_kw("else") {
                self.skip_newlines();
                else_body = self.parse_body(&["end"], false)?;
            }
            break;
        }
        self.expect_kw("end")?;
        let mut else_part = else_body;
        for (c, b) in branches.into_iter().rev() {
            else_part = vec![Node::If(Box::new(c), b, else_part)];
        }
        Ok(else_part.pop().unwrap_or(Node::Nil))
    }

    fn parse_unless(&mut self) -> Result<Node, String> {
        self.expect_kw("unless")?;
        let cond = self.parse_condition()?;
        self.eat_kw("then");
        self.skip_newlines();
        let body = self.parse_body(&["else", "end"], false)?;
        let mut else_body = Vec::new();
        if self.eat_kw("else") {
            self.skip_newlines();
            else_body = self.parse_body(&["end"], false)?;
        }
        self.expect_kw("end")?;
        Ok(Node::If(Box::new(cond), else_body, body))
    }

    fn parse_while(&mut self, until: bool) -> Result<Node, String> {
        self.advance(); // while / until
        let cond = self.parse_condition()?;
        self.eat_kw("do");
        self.skip_newlines();
        let body = self.parse_body(&["end"], false)?;
        self.expect_kw("end")?;
        Ok(Node::While {
            cond: Box::new(cond),
            body,
            until,
        })
    }

    fn parse_for(&mut self) -> Result<Node, String> {
        self.expect_kw("for")?;
        let mut vars = Vec::new();
        loop {
            let e = self.parse_expr(0)?;
            vars.push(self.expr_to_target(e)?);
            if !self.eat_op(",") {
                break;
            }
            self.skip_newlines();
        }
        self.expect_kw("in")?;
        let iter = self.parse_expr(0)?;
        self.eat_kw("do");
        self.skip_newlines();
        let body = self.parse_body(&["end"], false)?;
        self.expect_kw("end")?;
        Ok(Node::For {
            vars,
            iter: Box::new(iter),
            body,
        })
    }

    fn parse_case(&mut self) -> Result<Node, String> {
        self.expect_kw("case")?;
        let subject = if matches!(self.cur(), Tok::Newline) || self.is_kw("when") {
            None
        } else {
            Some(Box::new(self.parse_expr(0)?))
        };
        self.skip_newlines();
        let mut whens = Vec::new();
        while self.eat_kw("when") {
            let mut values = vec![self.parse_expr(0)?];
            while self.eat_op(",") {
                self.skip_newlines();
                values.push(self.parse_expr(0)?);
            }
            self.eat_kw("then");
            self.skip_newlines();
            let body = self.parse_body(&["when", "else", "end"], false)?;
            whens.push(When { values, body });
            self.skip_newlines();
        }
        let mut else_body = Vec::new();
        if self.eat_kw("else") {
            self.skip_newlines();
            else_body = self.parse_body(&["end"], false)?;
        }
        self.expect_kw("end")?;
        Ok(Node::Case {
            subject,
            whens,
            else_body,
        })
    }

    fn parse_begin(&mut self) -> Result<Node, String> {
        self.expect_kw("begin")?;
        self.skip_newlines();
        let body = self.parse_body(&["rescue", "else", "ensure", "end"], false)?;
        let node = self.parse_rescue_clauses(body)?;
        self.expect_kw("end")?;
        Ok(node)
    }

    /// Parse the `rescue`/`else`/`ensure` tail shared by `begin` and `def`
    /// bodies. The caller has already parsed the body and will consume `end`.
    fn parse_rescue_clauses(&mut self, body: Vec<Node>) -> Result<Node, String> {
        let mut rescues = Vec::new();
        while self.eat_kw("rescue") {
            let mut classes = Vec::new();
            if !matches!(self.cur(), Tok::Newline)
                && !self.is_op("=>")
                && !self.is_kw("then")
                && !self.is_op(";")
            {
                classes.push(self.parse_expr(0)?);
                while self.eat_op(",") {
                    self.skip_newlines();
                    classes.push(self.parse_expr(0)?);
                }
            }
            let var = if self.eat_op("=>") {
                let e = self.parse_expr(0)?;
                Some(self.expr_to_target(e)?)
            } else {
                None
            };
            self.eat_kw("then");
            self.skip_newlines();
            let rbody = self.parse_body(&["rescue", "else", "ensure", "end"], false)?;
            rescues.push(Rescue {
                classes,
                var,
                body: rbody,
            });
            self.skip_newlines();
        }
        let mut else_body = Vec::new();
        if self.eat_kw("else") {
            self.skip_newlines();
            else_body = self.parse_body(&["ensure", "end"], false)?;
        }
        let mut ensure = Vec::new();
        if self.eat_kw("ensure") {
            self.skip_newlines();
            ensure = self.parse_body(&["end"], false)?;
        }
        Ok(Node::Begin {
            body,
            rescues,
            else_body,
            ensure,
        })
    }

    fn parse_def(&mut self) -> Result<Node, String> {
        self.expect_kw("def")?;
        let mut singleton = false;
        let mut receiver: Option<Box<Node>> = None;
        if self.is_kw("self") && self.peek_op(1, ".") {
            self.advance();
            self.advance();
            singleton = true;
        } else if self.is_op("(") {
            let r = self.parse_primary_atom()?;
            self.expect_op(".")?;
            receiver = Some(Box::new(r));
            singleton = true;
        } else if matches!(
            self.cur(),
            Tok::Ident(_) | Tok::Const(_) | Tok::IVar(_) | Tok::GVar(_)
        ) && self.peek_op(1, ".")
        {
            let r = self.parse_primary_atom()?;
            self.expect_op(".")?;
            receiver = Some(Box::new(r));
            singleton = true;
        }
        let mut name = self.parse_method_name()?;
        // Setter method definition: def foo=(v). The `=` must be adjacent to
        // the name; `def foo = expr` is an endless method definition.
        if self.is_op("=")
            && !self.cur_tok().ws_before
            && (self.peek_op(1, "(") || matches!(self.peek_tok(1), Tok::Ident(_)))
        {
            self.advance();
            name.push('=');
        }
        self.push_scope();
        let params = self.parse_def_params()?;
        if self.eat_op("=") {
            self.skip_newlines();
            let expr = self.parse_statement()?;
            self.pop_scope();
            return Ok(Node::Def {
                name,
                params,
                body: Rc::new(vec![expr]),
                singleton,
                receiver,
            });
        }
        self.skip_separators();
        let body = self.parse_body(&["rescue", "else", "ensure", "end"], false)?;
        let body = self.parse_rescue_clauses(body)?;
        self.expect_kw("end")?;
        self.pop_scope();
        Ok(Node::Def {
            name,
            params,
            body: Rc::new(vec![body]),
            singleton,
            receiver,
        })
    }

    fn parse_def_params(&mut self) -> Result<Params, String> {
        if self.eat_op("(") {
            let p = self.parse_params(Some(")"))?;
            self.expect_op(")")?;
            Ok(p)
        } else if self.is_op("=")
            || matches!(self.cur(), Tok::Newline)
            || self.is_op(";")
            || self.is_kw("end")
        {
            Ok(Params::default())
        } else {
            self.parse_params(None)
        }
    }

    fn parse_params(&mut self, close: Option<&str>) -> Result<Params, String> {
        let mut p = Params::default();
        let mut seen_rest = false;
        let mut seen_optional = false;
        loop {
            self.skip_newlines();
            if let Some(c) = close {
                if self.is_op(c) {
                    break;
                }
            } else if self.at_statement_end() || self.is_kw("end") {
                break;
            }
            if self.is_op("...") {
                self.advance();
                p.rest = Some("__forward_args__".into());
                break;
            }
            if self.eat_op("**") {
                let name = self.expect_ident()?;
                self.declare(&name);
                p.kwrest = Some(name);
            } else if self.eat_op("*") {
                if matches!(self.cur(), Tok::Ident(_)) {
                    let name = self.expect_ident()?;
                    self.declare(&name);
                    p.rest = Some(name);
                } else {
                    p.rest = Some("__rest__".into());
                }
                seen_rest = true;
            } else if self.eat_op("&") {
                let name = self.expect_ident()?;
                self.declare(&name);
                p.block = Some(name);
            } else if self.is_op("(") {
                // Nested destructuring in parameters, e.g. `|(k, v)|`.
                let slot = format!("__destructure_{}__", p.required.len());
                let idx = p.required.len();
                p.required.push(slot);
                self.advance();
                let mut depth = 1;
                let mut names = Vec::new();
                while depth > 0 && !self.at_eof() {
                    if self.eat_op("(") {
                        depth += 1;
                    } else if self.eat_op(")") {
                        depth -= 1;
                    } else if let Tok::Ident(n) = self.cur().clone() {
                        self.declare(&n);
                        names.push(n);
                        self.advance();
                    } else {
                        self.advance();
                    }
                }
                if !names.is_empty() {
                    p.destructures.push((idx, names));
                }
            } else {
                let name = self.expect_ident()?;
                if self.is_op(":") {
                    // Keyword parameter.
                    self.advance();
                    if self.is_op(",")
                        || close.map(|c| self.is_op(c)).unwrap_or(false)
                        || matches!(self.cur(), Tok::Newline)
                    {
                        p.keywords.push((name.clone(), None));
                    } else {
                        let prev = self.no_bar;
                        self.no_bar = close == Some("|");
                        let default = self.parse_expr(0);
                        self.no_bar = prev;
                        p.keywords.push((name.clone(), Some(default?)));
                    }
                    self.declare(&name);
                } else if self.eat_op("=") {
                    let prev = self.no_bar;
                    self.no_bar = close == Some("|");
                    let default = self.parse_expr(0);
                    self.no_bar = prev;
                    let default = default?;
                    p.optional.push((name.clone(), default));
                    seen_optional = true;
                    self.declare(&name);
                } else if seen_rest || seen_optional {
                    p.post.push(name.clone());
                    self.declare(&name);
                } else {
                    p.required.push(name.clone());
                    self.declare(&name);
                }
            }
            self.skip_newlines();
            if self.eat_op(",") {
                continue;
            }
            break;
        }
        // Block parameter separator (|; a; b|): consume block-locals.
        if close.is_none() {
            // nothing
        }
        Ok(p)
    }

    fn parse_class(&mut self, is_module: bool) -> Result<Node, String> {
        self.advance();
        let absolute = self.eat_op("::");
        if self.is_op("<<") {
            self.advance();
            let target = self.parse_expr(0)?;
            self.skip_separators();
            self.push_scope();
            let body = self.parse_body(&["end"], false)?;
            self.expect_kw("end")?;
            self.pop_scope();
            return Ok(Node::SingletonClass {
                target: Box::new(target),
                body,
            });
        }
        let mut scope_node: Option<Box<Node>> = None;
        if !absolute && !matches!(self.cur(), Tok::Const(_)) {
            let prev = self.no_colon_colon;
            self.no_colon_colon = true;
            let e = self.parse_expr(0);
            self.no_colon_colon = prev;
            scope_node = Some(Box::new(e?));
            self.expect_op("::")?;
        }
        let mut path = vec![self.expect_const()?];
        while self.eat_op("::") {
            path.push(self.expect_const()?);
        }
        let superclass = if !is_module && self.eat_op("<") {
            Some(Box::new(self.parse_expr(0)?))
        } else {
            None
        };
        self.skip_newlines();
        self.push_scope();
        let body = self.parse_body(&["end"], false)?;
        self.expect_kw("end")?;
        self.pop_scope();
        Ok(Node::ClassDef {
            path,
            superclass,
            body,
            is_module,
            absolute,
            scope: scope_node,
        })
    }

    fn expect_ident(&mut self) -> Result<String, String> {
        match self.cur().clone() {
            Tok::Ident(s) => {
                self.advance();
                Ok(s)
            }
            _ => Err(self.err(format!("expected identifier, got {:?}", self.cur()))),
        }
    }

    fn expect_const(&mut self) -> Result<String, String> {
        match self.cur().clone() {
            Tok::Const(s) => {
                self.advance();
                Ok(s)
            }
            Tok::Ident(s) => {
                self.advance();
                Ok(s)
            }
            _ => Err(self.err(format!("expected constant, got {:?}", self.cur()))),
        }
    }

    fn parse_method_name(&mut self) -> Result<String, String> {
        match self.cur().clone() {
            Tok::Ident(s) | Tok::Const(s) => {
                self.advance();
                Ok(s)
            }
            Tok::Symbol(s) => {
                self.advance();
                Ok(s)
            }
            Tok::Op(op) => {
                if op == "[" {
                    self.advance();
                    self.expect_op("]")?;
                    let mut name = "[]".to_string();
                    if self.is_op("=") {
                        self.advance();
                        name.push('=');
                    }
                    Ok(name)
                } else {
                    self.advance();
                    Ok(op)
                }
            }
            _ => Err(self.err("expected method name")),
        }
    }

    // ----- expressions ----------------------------------------------------

    fn parse_expr(&mut self, min_bp: u8) -> Result<Node, String> {
        let mut lhs = self.parse_unary()?;

        loop {
            // Leading-dot continuation after a newline.
            if matches!(self.cur(), Tok::Newline) && (self.peek_op(1, ".") || self.peek_op(1, "&."))
            {
                self.skip_newlines();
            }

            if !self.no_assign {
                let assign_op = match self.cur() {
                    Tok::Op(o) if o == "=" => Some("=".to_string()),
                    Tok::Op(o)
                        if matches!(
                            o.as_str(),
                            "+=" | "-="
                                | "*="
                                | "/="
                                | "%="
                                | "**="
                                | "||="
                                | "&&="
                                | "&="
                                | "|="
                                | "^="
                                | "<<="
                                | ">>="
                        ) =>
                    {
                        Some(o.clone())
                    }
                    _ => None,
                };
                if let Some(op) = assign_op
                    && min_bp <= 10
                {
                    self.advance();
                    lhs = self.prepare_assign_lhs(lhs)?;
                    self.skip_newlines();
                    let prev = self.no_assign;
                    self.no_assign = false;
                    let rhs = self.parse_expr(10)?;
                    let rhs = self.maybe_rescue_modifier(rhs)?;
                    self.no_assign = prev;
                    if op == "=" {
                        lhs = Node::Asgn(Box::new(lhs), Box::new(rhs));
                    } else {
                        lhs = Node::OpAsgn(
                            Box::new(lhs),
                            op.trim_end_matches('=').to_string(),
                            Box::new(rhs),
                        );
                    }
                    continue;
                }
            }

            if self.is_op("?") && min_bp <= 15 {
                self.advance();
                self.skip_newlines();
                let then = self.parse_expr(0)?;
                self.skip_newlines();
                if !self.eat_op(":") {
                    return Err(self.err("expected ':' in ternary expression"));
                }
                self.skip_newlines();
                let els = self.parse_expr(15)?;
                lhs = Node::If(Box::new(lhs), vec![then], vec![els]);
                continue;
            }

            let op = match self.cur() {
                Tok::Op(o) => o.clone(),
                _ => break,
            };
            if self.no_bar && op == "|" {
                break;
            }
            let Some((lbp, rbp)) = infix_bp(&op) else {
                break;
            };
            if lbp < min_bp {
                break;
            }
            self.advance();
            self.skip_newlines();
            let rhs = if (op == ".." || op == "...") && !self.can_start_expr() {
                Node::Nil
            } else {
                self.parse_expr(rbp)?
            };
            lhs = match op.as_str() {
                "&&" => Node::And(Box::new(lhs), Box::new(rhs)),
                "||" => Node::Or(Box::new(lhs), Box::new(rhs)),
                ".." => Node::Range(Box::new(lhs), Box::new(rhs), false),
                "..." => Node::Range(Box::new(lhs), Box::new(rhs), true),
                _ => Node::BinOp(Box::new(lhs), op, Box::new(rhs)),
            };
        }
        Ok(lhs)
    }

    fn prepare_assign_lhs(&mut self, node: Node) -> Result<Node, String> {
        match node {
            Node::Var(_, _) | Node::Const(_, _) | Node::Index(_, _) => Ok(node),
            Node::Call {
                recv: None,
                name,
                args,
                block: None,
                safe_nav: _,
            } if args.is_empty() => {
                self.declare(&name);
                Ok(Node::Var(VarKind::Local, name))
            }
            Node::Call {
                recv: Some(_),
                block: None,
                ..
            } => Ok(node),
            _ => Err(self.err("invalid assignment target")),
        }
    }

    fn parse_unary(&mut self) -> Result<Node, String> {
        if self.eat_kw("not") {
            let e = self.parse_expr(5)?;
            return Ok(Node::Not(Box::new(e)));
        }
        if self.is_kw("defined?") {
            self.advance();
            let e = self.parse_unary()?;
            return Ok(Node::Defined(Box::new(e)));
        }
        if self.eat_op("!") {
            let e = self.parse_unary_bp(85)?;
            return Ok(Node::Not(Box::new(e)));
        }
        if self.eat_op("~") {
            let e = self.parse_unary_bp(85)?;
            return Ok(Node::UnOp("~".into(), Box::new(e)));
        }
        if self.eat_op("-") {
            if !self.cur_tok().ws_before {
                match self.cur().clone() {
                    Tok::Int(i) => {
                        self.advance();
                        if self.is_op("**") {
                            self.advance();
                            self.skip_newlines();
                            let rhs = self.parse_expr(99)?;
                            return Ok(Node::UnOp(
                                "-".into(),
                                Box::new(Node::BinOp(
                                    Box::new(Node::Int(i)),
                                    "**".into(),
                                    Box::new(rhs),
                                )),
                            ));
                        }
                        let n = Node::Int(i.wrapping_neg());
                        return self.parse_postfix(n);
                    }
                    Tok::Float(f) => {
                        self.advance();
                        if self.is_op("**") {
                            self.advance();
                            self.skip_newlines();
                            let rhs = self.parse_expr(99)?;
                            return Ok(Node::UnOp(
                                "-".into(),
                                Box::new(Node::BinOp(
                                    Box::new(Node::Float(f)),
                                    "**".into(),
                                    Box::new(rhs),
                                )),
                            ));
                        }
                        let n = Node::Float(-f);
                        return self.parse_postfix(n);
                    }
                    _ => {}
                }
            }
            let e = self.parse_unary_bp(85)?;
            return Ok(Node::UnOp("-".into(), Box::new(e)));
        }
        if self.eat_op("+") {
            if !self.cur_tok().ws_before {
                match self.cur().clone() {
                    Tok::Int(_) | Tok::Float(_) => {
                        let n = self.parse_primary_atom()?;
                        return self.parse_postfix(n);
                    }
                    _ => {}
                }
            }
            let e = self.parse_unary_bp(85)?;
            return Ok(Node::UnOp("+".into(), Box::new(e)));
        }
        if self.eat_op("*") {
            let e = self.parse_unary_bp(75)?;
            return Ok(Node::UnOp("*".into(), Box::new(e)));
        }
        if self.eat_op("&") {
            let e = self.parse_unary_bp(75)?;
            return Ok(Node::UnOp("&".into(), Box::new(e)));
        }
        self.parse_primary()
    }

    fn parse_unary_bp(&mut self, min_bp: u8) -> Result<Node, String> {
        let lhs = self.parse_unary()?;
        // Only the right-associative exponentiation operator is relevant here;
        // anything else is handled by parse_expr around the unary expression.
        if self.is_op("**") && min_bp <= 100 {
            self.advance();
            self.skip_newlines();
            let rhs = self.parse_expr(99)?;
            return Ok(Node::BinOp(Box::new(lhs), "**".into(), Box::new(rhs)));
        }
        Ok(lhs)
    }

    fn parse_primary(&mut self) -> Result<Node, String> {
        let mut node = self.parse_primary_atom()?;
        node = self.parse_postfix(node)?;
        Ok(node)
    }

    fn parse_primary_atom(&mut self) -> Result<Node, String> {
        match self.cur().clone() {
            Tok::Int(i) => {
                self.advance();
                Ok(Node::Int(i))
            }
            Tok::Float(f) => {
                self.advance();
                Ok(Node::Float(f))
            }
            Tok::Str(parts) => {
                self.advance();
                // Adjacent string literals are concatenated (`"a" "b"`, and
                // `\`-continued literals). A real newline emits a token, so
                // only same-expression literals merge here.
                let mut all = parts;
                while let Tok::Str(more) = self.cur().clone() {
                    self.advance();
                    all.extend(more);
                }
                let mut out = Vec::new();
                for p in all {
                    match p {
                        RawStrPart::Lit(s) => out.push(StrPart::Lit(s)),
                        RawStrPart::Interp(code) => {
                            let nodes = self.parse_interp(&code)?;
                            let expr = nodes.into_iter().last().unwrap_or(Node::Nil);
                            out.push(StrPart::Interp(Box::new(expr)));
                        }
                    }
                }
                Ok(Node::Str(out))
            }
            Tok::DynSymbol(parts) => {
                self.advance();
                let mut out = Vec::new();
                for p in parts {
                    match p {
                        RawStrPart::Lit(s) => out.push(StrPart::Lit(s)),
                        RawStrPart::Interp(code) => {
                            let nodes = self.parse_interp(&code)?;
                            let expr = nodes.into_iter().last().unwrap_or(Node::Nil);
                            out.push(StrPart::Interp(Box::new(expr)));
                        }
                    }
                }
                Ok(Node::DynSymbol(out))
            }
            Tok::Words(words) => {
                self.advance();
                let mut items = Vec::with_capacity(words.len());
                for parts in words {
                    let mut out = Vec::new();
                    for p in parts {
                        match p {
                            RawStrPart::Lit(s) => out.push(StrPart::Lit(s)),
                            RawStrPart::Interp(code) => {
                                let nodes = self.parse_interp(&code)?;
                                let expr = nodes.into_iter().last().unwrap_or(Node::Nil);
                                out.push(StrPart::Interp(Box::new(expr)));
                            }
                        }
                    }
                    items.push(Arg::Pos(Node::Str(out)));
                }
                Ok(Node::Array(items))
            }
            Tok::Symbols(words) => {
                self.advance();
                let mut items = Vec::with_capacity(words.len());
                for parts in words {
                    if parts.iter().any(|p| matches!(p, RawStrPart::Interp(_))) {
                        let mut out = Vec::new();
                        for p in parts {
                            match p {
                                RawStrPart::Lit(s) => out.push(StrPart::Lit(s)),
                                RawStrPart::Interp(code) => {
                                    let nodes = self.parse_interp(&code)?;
                                    let expr = nodes.into_iter().last().unwrap_or(Node::Nil);
                                    out.push(StrPart::Interp(Box::new(expr)));
                                }
                            }
                        }
                        items.push(Arg::Pos(Node::DynSymbol(out)));
                    } else {
                        let mut s = String::new();
                        for p in parts {
                            if let RawStrPart::Lit(t) = p {
                                s.push_str(&t);
                            }
                        }
                        items.push(Arg::Pos(Node::Symbol(s)));
                    }
                }
                Ok(Node::Array(items))
            }
            Tok::Symbol(s) => {
                self.advance();
                Ok(Node::Symbol(s))
            }
            Tok::IVar(s) => {
                self.advance();
                Ok(Node::Var(VarKind::Instance, s))
            }
            Tok::CVar(s) => {
                self.advance();
                Ok(Node::Var(VarKind::Class, s))
            }
            Tok::GVar(s) => {
                self.advance();
                Ok(Node::Var(VarKind::Global, s))
            }
            Tok::Const(name) => {
                self.advance();
                Ok(Node::Const(None, name))
            }
            Tok::Ident(name) => self.parse_ident_primary(name),
            Tok::Op(op) => match op.as_str() {
                "(" => {
                    self.advance();
                    self.skip_separators();
                    if self.eat_op(")") {
                        return Ok(Node::Nil);
                    }
                    let mut body = Vec::new();
                    while !self.is_op(")") && !self.at_eof() {
                        body.push(self.parse_statement()?);
                        self.skip_separators();
                    }
                    self.expect_op(")")?;
                    Ok(if body.len() == 1 {
                        body.into_iter().next().unwrap()
                    } else {
                        Node::Begin {
                            body,
                            rescues: Vec::new(),
                            else_body: Vec::new(),
                            ensure: Vec::new(),
                        }
                    })
                }
                "[" => self.parse_array_literal(),
                "{" => self.parse_hash_literal(),
                "::" => {
                    self.advance();
                    let name = self.expect_const()?;
                    Ok(Node::Const(None, name))
                }
                ".." | "..." => {
                    let exclude = op == "...";
                    self.advance();
                    let end = if self.can_start_expr() {
                        self.parse_expr(36)?
                    } else {
                        Node::Nil
                    };
                    Ok(Node::Range(Box::new(Node::Nil), Box::new(end), exclude))
                }
                "->" => self.parse_lambda(),
                _ => Err(self.err(format!("unexpected operator {op:?}"))),
            },
            Tok::Newline => Err(self.err("unexpected newline")),
            Tok::Eof => Err(self.err("unexpected end of input")),
        }
    }

    fn parse_ident_primary(&mut self, name: String) -> Result<Node, String> {
        // Numbered block parameters (`_1`, `_2`, ...) are always locals; they
        // are bound automatically when a block is invoked.
        if is_numbered_param(&name) {
            self.advance();
            return Ok(Node::Var(VarKind::Local, name));
        }
        match name.as_str() {
            "nil" => {
                self.advance();
                Ok(Node::Nil)
            }
            "true" => {
                self.advance();
                Ok(Node::True)
            }
            "false" => {
                self.advance();
                Ok(Node::False)
            }
            "self" => {
                self.advance();
                Ok(Node::SelfVal)
            }
            "if" => self.parse_if(),
            "unless" => self.parse_unless(),
            "case" => self.parse_case(),
            "begin" => self.parse_begin(),
            "while" => self.parse_while(false),
            "until" => self.parse_while(true),
            "for" => self.parse_for(),
            "def" => self.parse_def(),
            "class" => self.parse_class(false),
            "module" => self.parse_class(true),
            "yield" => {
                self.advance();
                let args = if self.is_op("(") {
                    self.advance();
                    let a = self.parse_call_args(")")?;
                    self.expect_op(")")?;
                    a
                } else if self.can_start_command_arg() {
                    self.parse_command_args()?
                } else {
                    Vec::new()
                };
                Ok(Node::Yield(args))
            }
            "super" => {
                self.advance();
                let forward;
                let mut args = Vec::new();
                let mut block = None;
                if self.is_op("(") {
                    self.advance();
                    args = self.parse_call_args(")")?;
                    self.expect_op(")")?;
                    forward = false;
                } else if self.can_start_command_arg() {
                    args = self.parse_command_args()?;
                    forward = false;
                } else {
                    forward = true;
                }
                if (self.is_op("{") || self.is_kw("do")) && self.disallow_do == 0 {
                    block = Some(self.parse_block(self.is_op("{"))?);
                }
                Ok(Node::Super {
                    args,
                    block,
                    forward,
                })
            }
            "return" | "break" | "next" => {
                // Reached in expression position; treat like the statement form.
                self.parse_core_statement()
            }
            "__method__" => {
                self.advance();
                Ok(Node::Call {
                    recv: None,
                    name: "__method__".into(),
                    args: Vec::new(),
                    block: None,
                    safe_nav: false,
                })
            }
            _ => {
                if self.is_local(&name) {
                    self.advance();
                    return Ok(Node::Var(VarKind::Local, name));
                }
                self.advance();
                let call = if self.is_op("(") && !self.cur_tok().ws_before {
                    self.advance();
                    let args = self.parse_call_args(")")?;
                    self.expect_op(")")?;
                    Node::Call {
                        recv: None,
                        name,
                        args,
                        block: None,
                        safe_nav: false,
                    }
                } else if self.is_op("[") && !self.cur_tok().ws_before {
                    Node::Call {
                        recv: None,
                        name,
                        args: Vec::new(),
                        block: None,
                        safe_nav: false,
                    }
                } else if self.can_start_command_arg() {
                    let args = self.parse_command_args()?;
                    Node::Call {
                        recv: None,
                        name,
                        args,
                        block: None,
                        safe_nav: false,
                    }
                } else {
                    Node::Call {
                        recv: None,
                        name,
                        args: Vec::new(),
                        block: None,
                        safe_nav: false,
                    }
                };
                Ok(call)
            }
        }
    }

    fn parse_postfix(&mut self, mut node: Node) -> Result<Node, String> {
        loop {
            if matches!(self.cur(), Tok::Newline) && (self.peek_op(1, ".") || self.peek_op(1, "&."))
            {
                self.skip_newlines();
            }
            if self.is_op(".") || self.is_op("&.") {
                let safe = self.is_op("&.");
                self.advance();
                let name = if self.is_op("(") {
                    "call".to_string()
                } else {
                    self.parse_method_name()?
                };
                let mut args = Vec::new();
                if self.is_op("(") && !self.cur_tok().ws_before {
                    self.advance();
                    args = self.parse_call_args(")")?;
                    self.expect_op(")")?;
                } else if self.is_op("[") && !self.cur_tok().ws_before {
                    // index on the call result
                } else if self.can_start_command_arg() {
                    args = self.parse_command_args()?;
                }
                node = Node::Call {
                    recv: Some(Box::new(node)),
                    name,
                    args,
                    block: None,
                    safe_nav: safe,
                };
                continue;
            }
            if self.is_op("::") && !self.no_colon_colon {
                self.advance();
                if let Tok::Const(name) = self.cur().clone() {
                    self.advance();
                    node = Node::Const(Some(Box::new(node)), name);
                } else {
                    let name = self.parse_method_name()?;
                    let mut args = Vec::new();
                    if self.is_op("(") {
                        self.advance();
                        args = self.parse_call_args(")")?;
                        self.expect_op(")")?;
                    }
                    node = Node::Call {
                        recv: Some(Box::new(node)),
                        name,
                        args,
                        block: None,
                        safe_nav: false,
                    };
                }
                continue;
            }
            if self.is_op("[") {
                self.advance();
                let args = self.parse_call_args("]")?;
                self.expect_op("]")?;
                node = Node::Index(Box::new(node), args);
                continue;
            }
            if self.is_op("{") {
                let is_call = matches!(&node, Node::Call { block: None, .. });
                if is_call {
                    let b = self.parse_block(true)?;
                    let Node::Call {
                        recv,
                        name,
                        args,
                        safe_nav,
                        ..
                    } = std::mem::replace(&mut node, Node::Nil)
                    else {
                        unreachable!()
                    };
                    node = Node::Call {
                        recv,
                        name,
                        args,
                        block: Some(b),
                        safe_nav,
                    };
                    continue;
                }
                break;
            }
            if self.is_kw("do") && self.disallow_do == 0 {
                let is_call = matches!(&node, Node::Call { block: None, .. });
                if is_call {
                    let b = self.parse_block(false)?;
                    let Node::Call {
                        recv,
                        name,
                        args,
                        safe_nav,
                        ..
                    } = std::mem::replace(&mut node, Node::Nil)
                    else {
                        unreachable!()
                    };
                    node = Node::Call {
                        recv,
                        name,
                        args,
                        block: Some(b),
                        safe_nav,
                    };
                    continue;
                }
                break;
            }
            break;
        }
        Ok(node)
    }

    fn parse_array_literal(&mut self) -> Result<Node, String> {
        self.expect_op("[")?;
        self.skip_newlines();
        let mut items = Vec::new();
        if self.eat_op("]") {
            return Ok(Node::Array(items));
        }
        loop {
            self.skip_newlines();
            if self.eat_op("*") {
                items.push(Arg::Splat(self.parse_expr(0)?));
            } else {
                items.push(Arg::Pos(self.parse_expr(0)?));
            }
            self.skip_newlines();
            if self.eat_op(",") {
                self.skip_newlines();
                if self.is_op("]") {
                    self.advance();
                    break;
                }
                continue;
            }
            self.expect_op("]")?;
            break;
        }
        Ok(Node::Array(items))
    }

    fn parse_hash_literal(&mut self) -> Result<Node, String> {
        self.expect_op("{")?;
        self.skip_newlines();
        let mut entries: Vec<HashEntry> = Vec::new();
        if self.eat_op("}") {
            return Ok(Node::HashSplat(entries));
        }
        loop {
            self.skip_newlines();
            if self.eat_op("**") {
                let e = self.parse_expr(0)?;
                entries.push(HashEntry::Splat(e));
            } else if self.is_label() {
                let key = self.parse_label_key()?;
                self.expect_op(":")?;
                let val = if self.shorthand_omitted("}") {
                    self.shorthand_value(&key)
                } else {
                    self.skip_newlines();
                    self.parse_expr(0)?
                };
                entries.push(HashEntry::Pair(Node::Symbol(key), val));
            } else {
                let key = self.parse_expr(0)?;
                self.expect_op("=>")?;
                self.skip_newlines();
                let val = self.parse_expr(0)?;
                entries.push(HashEntry::Pair(key, val));
            }
            self.skip_newlines();
            if self.eat_op(",") {
                self.skip_newlines();
                if self.is_op("}") {
                    self.advance();
                    break;
                }
                continue;
            }
            self.expect_op("}")?;
            break;
        }
        Ok(Node::HashSplat(entries))
    }

    fn is_label(&self) -> bool {
        match self.cur() {
            Tok::Ident(_) | Tok::Const(_) => self.peek_op(1, ":"),
            Tok::Str(parts) => parts.len() == 1 && self.peek_op(1, ":"),
            Tok::DynSymbol(_) => self.peek_op(1, ":"),
            _ => false,
        }
    }

    /// Whether a `key:` label was written without a value (`{x:}`), i.e. the
    /// next token ends the entry.
    fn shorthand_omitted(&self, close: &str) -> bool {
        if self.is_op(",") {
            return true;
        }
        if !close.is_empty() && self.is_op(close) {
            return true;
        }
        matches!(self.cur(), Tok::Newline | Tok::Eof)
            || self.is_op(")")
            || self.is_op("]")
            || self.is_op("}")
            || self.is_op(";")
    }

    /// The implicit value for `{x:}`: the local variable when one exists,
    /// otherwise a zero-argument self call.
    fn shorthand_value(&self, key: &str) -> Node {
        if self.is_local(key) {
            Node::Var(VarKind::Local, key.to_string())
        } else {
            Node::Call {
                recv: None,
                name: key.to_string(),
                args: Vec::new(),
                block: None,
                safe_nav: false,
            }
        }
    }

    fn parse_label_key(&mut self) -> Result<String, String> {
        match self.cur().clone() {
            Tok::Ident(s) | Tok::Const(s) => {
                self.advance();
                Ok(s)
            }
            Tok::Str(parts) => {
                self.advance();
                match parts.into_iter().next() {
                    Some(RawStrPart::Lit(s)) => Ok(s),
                    _ => Err(self.err("interpolated hash label")),
                }
            }
            _ => Err(self.err("expected hash label")),
        }
    }

    fn parse_call_args(&mut self, close: &str) -> Result<Vec<Arg>, String> {
        let mut args = Vec::new();
        let mut kw: Vec<(Node, Node)> = Vec::new();
        self.skip_newlines();
        if self.is_op(close) {
            return Ok(args);
        }
        loop {
            self.skip_newlines();
            if self.eat_op("**") {
                let e = self.parse_expr(0)?;
                args.push(Arg::Splat(e));
            } else if self.eat_op("&") {
                let e = self.parse_expr(0)?;
                args.push(Arg::BlockPass(e));
            } else if self.eat_op("*") {
                let e = self.parse_expr(0)?;
                args.push(Arg::Splat(e));
            } else if self.is_label() {
                let key = self.parse_label_key()?;
                self.expect_op(":")?;
                let val = if self.shorthand_omitted(close) {
                    self.shorthand_value(&key)
                } else {
                    self.skip_newlines();
                    self.parse_expr(0)?
                };
                kw.push((Node::Symbol(key), val));
            } else {
                args.push(Arg::Pos(self.parse_expr(0)?));
            }
            self.skip_newlines();
            if self.eat_op(",") {
                self.skip_newlines();
                if self.is_op(close) {
                    break;
                }
                continue;
            }
            break;
        }
        if !kw.is_empty() {
            args.push(Arg::Pos(Node::KwHash(kw)));
        }
        Ok(args)
    }

    fn parse_command_args(&mut self) -> Result<Vec<Arg>, String> {
        let mut args = Vec::new();
        let mut kw: Vec<(Node, Node)> = Vec::new();
        loop {
            if self.eat_op("&") {
                let e = self.parse_expr(0)?;
                args.push(Arg::BlockPass(e));
            } else if self.eat_op("*") {
                self.disallow_do += 1;
                let e = self.parse_expr(0);
                self.disallow_do -= 1;
                args.push(Arg::Splat(e?));
            } else if self.is_label() {
                let key = self.parse_label_key()?;
                self.expect_op(":")?;
                let val = if self.shorthand_omitted("") {
                    self.shorthand_value(&key)
                } else {
                    self.skip_newlines();
                    self.parse_expr(0)?
                };
                kw.push((Node::Symbol(key), val));
            } else {
                self.disallow_do += 1;
                let e = self.parse_expr(0);
                self.disallow_do -= 1;
                args.push(Arg::Pos(e?));
            }
            if self.eat_op(",") {
                self.skip_newlines();
                continue;
            }
            break;
        }
        if !kw.is_empty() {
            args.push(Arg::Pos(Node::KwHash(kw)));
        }
        Ok(args)
    }

    fn parse_block(&mut self, brace: bool) -> Result<BlockLit, String> {
        if brace {
            self.expect_op("{")?;
        } else {
            self.expect_kw("do")?;
        }
        self.push_scope();
        let mut params = Params::default();
        self.skip_newlines();
        if self.eat_op("|") {
            params = self.parse_params(Some("|"))?;
            self.expect_op("|")?;
        } else if self.is_op("||") {
            self.advance();
        }
        self.skip_separators();
        let body = self.parse_body(&["end"], brace)?;
        if brace {
            self.expect_op("}")?;
        } else {
            self.expect_kw("end")?;
        }
        self.pop_scope();
        Ok(BlockLit {
            params,
            body: Rc::new(body),
        })
    }

    fn parse_lambda(&mut self) -> Result<Node, String> {
        self.expect_op("->")?;
        self.push_scope();
        let mut params = Params::default();
        if self.eat_op("(") {
            params = self.parse_params(Some(")"))?;
            self.expect_op(")")?;
        } else if matches!(self.cur(), Tok::Ident(_)) || self.is_op("*") || self.is_op("&") {
            params = self.parse_params(None)?;
        }
        self.skip_newlines();
        let brace = self.is_op("{");
        if !brace && !self.is_kw("do") {
            return Err(self.err("expected block for lambda"));
        }
        if brace {
            self.expect_op("{")?;
        } else {
            self.expect_kw("do")?;
        }
        self.skip_separators();
        let body = self.parse_body(&["end"], brace)?;
        if brace {
            self.expect_op("}")?;
        } else {
            self.expect_kw("end")?;
        }
        self.pop_scope();
        Ok(Node::Lambda(BlockLit {
            params,
            body: Rc::new(body),
        }))
    }

    fn can_start_expr(&self) -> bool {
        match self.cur() {
            Tok::Int(_)
            | Tok::Float(_)
            | Tok::Str(_)
            | Tok::DynSymbol(_)
            | Tok::Words(_)
            | Tok::Symbols(_)
            | Tok::Symbol(_)
            | Tok::Ident(_)
            | Tok::Const(_)
            | Tok::IVar(_)
            | Tok::CVar(_)
            | Tok::GVar(_) => true,
            Tok::Op(o) => matches!(
                o.as_str(),
                "(" | "[" | "{" | "!" | "~" | "-" | "+" | "*" | "&" | "::" | "->" | ".." | "..."
            ),
            _ => false,
        }
    }

    fn can_start_command_arg(&self) -> bool {
        if self.cur_tok().nl_before {
            return false;
        }
        match self.cur() {
            Tok::Int(_)
            | Tok::Float(_)
            | Tok::Str(_)
            | Tok::DynSymbol(_)
            | Tok::Words(_)
            | Tok::Symbols(_)
            | Tok::Symbol(_)
            | Tok::Const(_)
            | Tok::IVar(_)
            | Tok::CVar(_)
            | Tok::GVar(_) => true,
            Tok::Ident(name) => !matches!(
                name.as_str(),
                "do" | "end"
                    | "then"
                    | "else"
                    | "elsif"
                    | "when"
                    | "rescue"
                    | "ensure"
                    | "if"
                    | "unless"
                    | "while"
                    | "until"
                    | "for"
                    | "case"
                    | "in"
                    | "and"
                    | "or"
                    | "not"
                    | "class"
                    | "module"
                    | "return"
                    | "break"
                    | "next"
                    | "redo"
                    | "retry"
                    | "yield"
                    | "super"
                    | "alias"
                    | "undef"
            ),
            Tok::Op(o) => match o.as_str() {
                "(" | "->" => true,
                "[" => self.cur_tok().ws_before,
                // `foo::Bar` is a constant lookup; only `foo ::Bar` (with a
                // space) is a command argument.
                "::" => self.cur_tok().ws_before,
                "!" | "~" => !self.peek_token(1).ws_before,
                "-" | "+" => {
                    self.cur_tok().ws_before
                        && !self.peek_token(1).ws_before
                        && matches!(
                            self.peek_tok(1),
                            Tok::Int(_)
                                | Tok::Float(_)
                                | Tok::Ident(_)
                                | Tok::Const(_)
                                | Tok::IVar(_)
                                | Tok::GVar(_)
                                | Tok::Op(_)
                        )
                }
                "*" | "&" => {
                    self.cur_tok().ws_before
                        && !self.peek_token(1).ws_before
                        && self.can_start_expr()
                }
                _ => false,
            },
            _ => false,
        }
    }
}

fn infix_bp(op: &str) -> Option<(u8, u8)> {
    Some(match op {
        "||" => (20, 21),
        "&&" => (30, 31),
        ".." | "..." => (35, 36),
        "==" | "!=" | "===" | "=~" | "!~" => (40, 41),
        "<" | "<=" | ">" | ">=" | "<=>" => (45, 46),
        "|" => (50, 51),
        "^" => (51, 52),
        "&" => (52, 53),
        "<<" | ">>" => (60, 61),
        "+" | "-" => (70, 71),
        "*" | "/" | "%" => (80, 81),
        "**" => (100, 99),
        _ => return None,
    })
}

fn is_numbered_param(name: &str) -> bool {
    let mut chars = name.chars();
    if chars.next() != Some('_') {
        return false;
    }
    let rest: String = chars.collect();
    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
}
