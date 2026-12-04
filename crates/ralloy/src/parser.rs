use crate::library;
use crate::syntax::{
    Binary, Declaration, Expr, Field, Module, Mult, Parent, Predicate, Quantifier, RawCommand,
    RawScope, Signature, Unary,
};
use crate::{DeclarationCounts, Error, ErrorKind, Kind};
use std::collections::{BTreeMap, BTreeSet};

struct Parser {
    tokens: Vec<String>,
    position: usize,
    depth: usize,
}

/// Parses a model whose `open`s name modules supplied by the host (by path)
/// or built in (`util/boolean`). Each opened module is merged once; its
/// commands are dropped and its declarations remember the module.
pub(crate) fn parse_with_modules(
    source: &str,
    modules: &BTreeMap<String, String>,
) -> Result<Module, Error> {
    let mut loader = Loader {
        modules,
        loaded: BTreeSet::new(),
        merged: Module::default(),
    };
    loader.load(None, source)?;
    let mut module = loader.merged;
    if module.commands.is_empty() {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "at least one run/check is required",
        ));
    }
    for (signature, body) in std::mem::take(&mut module.signature_facts) {
        let fact = signature_fact(&module, &signature, body);
        module.facts.push(fact);
    }
    resolve_calls(&mut module);
    Ok(module)
}

struct Loader<'a> {
    modules: &'a BTreeMap<String, String>,
    loaded: BTreeSet<String>,
    merged: Module,
}
impl Loader<'_> {
    /// Loads a module (the root when `path` is `None`) after the modules it
    /// opens, and merges its declarations.
    fn load(&mut self, path: Option<&str>, source: &str) -> Result<(), Error> {
        let mut parser = Parser {
            tokens: tokenize(source)?,
            position: 0,
            depth: 0,
        };
        let mut prefixes: BTreeSet<String> = BTreeSet::from(["this".to_owned()]);
        if parser.take("module") {
            prefixes.insert(parser.name()?);
            if parser.peek() == "[" {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    format!("parameterized module {}", path.unwrap_or("")),
                ));
            }
        }
        while parser.take("open") {
            let opened = parser.name()?;
            if parser.peek() == "[" {
                return Err(Error::new(
                    ErrorKind::Unsupported,
                    format!("parameterized module {opened}"),
                ));
            }
            if parser.take("as") {
                prefixes.insert(parser.name()?);
            }
            prefixes.insert(opened.clone());
            if self.loaded.insert(opened.clone()) {
                let text = match self.modules.get(&opened) {
                    Some(text) => text.as_str(),
                    None => library::source(&opened).ok_or_else(|| {
                        Error::new(
                            ErrorKind::Unsupported,
                            format!("module {opened} is neither supplied nor built in"),
                        )
                    })?,
                };
                self.load(Some(&opened), text)?;
            }
        }
        // `alias/Name`, `path/Name` and `this/Name` all name `Name`: the
        // merged module has one namespace.
        for token in &mut parser.tokens[parser.position..] {
            if let Some((prefix, name)) = token.rsplit_once('/')
                && prefixes.contains(prefix)
            {
                *token = name.to_owned();
            }
        }
        let module = parser.module()?;
        self.merge(path, module)
    }
    fn merge(&mut self, path: Option<&str>, module: Module) -> Result<(), Error> {
        let here = path.unwrap_or("the model");
        let claim = |merged: &mut Module, name: &str| -> Result<(), Error> {
            if let Some(other) = merged.origins.get(name) {
                return Err(Error::new(
                    ErrorKind::Type,
                    format!("{name} is declared in both {other} and {here}"),
                ));
            }
            merged.origins.insert(name.to_owned(), here.to_owned());
            Ok(())
        };
        let merged = &mut self.merged;
        for signature in &module.signatures {
            claim(merged, &signature.name)?;
        }
        for name in module.predicates.keys().chain(module.assertions.keys()) {
            claim(merged, name)?;
        }
        for field in &module.fields {
            claim(merged, &field.name)?;
        }
        merged.signatures.extend(module.signatures);
        merged.fields.extend(module.fields);
        merged.facts.extend(module.facts);
        merged.signature_facts.extend(module.signature_facts);
        merged.predicates.extend(module.predicates);
        merged.assertions.extend(module.assertions);
        if path.is_none() {
            merged.commands = module.commands;
            // Only declarations of opened modules keep an origin.
            merged.origins.retain(|_, origin| origin != "the model");
        }
        DeclarationCounts {
            signatures: merged.signatures.len(),
            fields: merged.fields.len(),
            predicates_and_assertions: merged.predicates.len() + merged.assertions.len(),
            commands: merged.commands.len(),
        }
        .check_limits()
    }
}

fn tokenize(source: &str) -> Result<Vec<String>, Error> {
    if source.len() > 1_048_576 {
        return Err(Error::new(ErrorKind::Resource, "source exceeds 1 MiB"));
    }
    let bytes = source.as_bytes();
    let mut tokens = Vec::new();
    let mut position = 0;
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    while position < bytes.len() {
        if bytes[position].is_ascii_whitespace() {
            position += 1;
            continue;
        }
        if source[position..].starts_with("//") || source[position..].starts_with("--") {
            while position < bytes.len() && bytes[position] != b'\n' {
                position += 1;
            }
            continue;
        }
        if source[position..].starts_with("/*") {
            let Some(end) = source[position + 2..].find("*/") else {
                return Err(Error::new(ErrorKind::Syntax, "unterminated comment"));
            };
            position += end + 4;
            continue;
        }
        let start = position;
        if word(bytes[position]) {
            // A qualified name `a/b/Name` is one token. After the first
            // character a name may hold `"` (Alloy's `b"`).
            loop {
                while position < bytes.len() && (word(bytes[position]) || bytes[position] == b'"') {
                    position += 1;
                }
                if position + 1 < bytes.len()
                    && bytes[position] == b'/'
                    && (bytes[position + 1].is_ascii_alphabetic() || bytes[position + 1] == b'_')
                {
                    position += 1;
                } else {
                    break;
                }
            }
        } else if let Some(operator) = [
            "<=>", "=>", "=<", "<=", ">=", "->", "<:", ":>", "&&", "||", "!=", "!in",
        ]
        .into_iter()
        .find(|operator| source[position..].starts_with(operator))
        {
            position += operator.len();
        } else if b"{}()[],:|.+-&=~^*!;<>#'".contains(&bytes[position]) {
            position += 1;
        } else {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!("token at byte {position}"),
            ));
        }
        if position - start > 256 {
            return Err(Error::new(ErrorKind::Resource, "token exceeds 256 bytes"));
        }
        tokens.push(source[start..position].to_owned());
        if tokens.len() > 100_000 {
            return Err(Error::new(ErrorKind::Resource, "too many tokens"));
        }
    }
    Ok(tokens)
}

/// Resolves `name[...]`, receiver calls and runs of parameterized preds
/// (plan 0081). A call of a pred/fun stays `Apply`; `e[a, b]` of anything
/// else is the box join `b.(a.e)`; `a.P[b]` is `P[a, b]` and `p.f` is `f[p]`
/// for a pred/fun with parameters; `run P` with parameters is
/// `some params | P[params]`.
fn resolve_calls(module: &mut Module) {
    let arities: std::collections::BTreeMap<String, usize> = module
        .predicates
        .iter()
        .map(|(name, predicate)| (name.clone(), predicate.arity()))
        .collect();
    let resolve = |expression: Expr| resolve(expression, &arities);
    for fact in &mut module.facts {
        *fact = resolve(std::mem::replace(fact, Expr::Block(vec![])));
    }
    for body in module.assertions.values_mut() {
        *body = resolve(std::mem::replace(body, Expr::Block(vec![])));
    }
    for predicate in module.predicates.values_mut() {
        predicate.body = resolve(std::mem::replace(&mut predicate.body, Expr::Block(vec![])));
        for param in &mut predicate.params {
            param.domain = resolve(std::mem::replace(&mut param.domain, Expr::Block(vec![])));
        }
    }
    for command in &mut module.commands {
        let body = std::mem::replace(&mut command.body, Expr::Block(vec![]));
        command.body = match body {
            Expr::Name(name)
                if command.kind == Kind::Run
                    && arities.get(&name).is_some_and(|arity| *arity > 0) =>
            {
                let params = module.predicates[&name].params.clone();
                let arguments = params
                    .iter()
                    .flat_map(|param| param.names.iter().cloned().map(Expr::Name))
                    .collect();
                Expr::Quantified(
                    Quantifier::Some,
                    params,
                    Box::new(Expr::Apply(name, arguments)),
                )
            }
            body => resolve(body),
        };
    }
}
/// Integer functions that are calls rather than box joins (plan 0082).
pub(crate) const BUILTINS: [&str; 6] = ["plus", "minus", "mul", "div", "rem", "negate"];
fn resolve(expression: Expr, arities: &std::collections::BTreeMap<String, usize>) -> Expr {
    let go = |expression: Expr| resolve(expression, arities);
    match expression {
        Expr::Apply(name, arguments) => {
            let arguments: Vec<Expr> = arguments.into_iter().map(go).collect();
            if arities.contains_key(&name) || BUILTINS.contains(&name.as_str()) {
                Expr::Apply(name, arguments)
            } else {
                arguments
                    .into_iter()
                    .fold(Expr::Name(name), |joined, argument| {
                        Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
                    })
            }
        }
        Expr::Binary(Binary::Join, left, right) => {
            let left = go(*left);
            match *right {
                Expr::Apply(name, arguments) if arities.contains_key(&name) => {
                    let mut all = vec![left];
                    all.extend(arguments.into_iter().map(go));
                    Expr::Apply(name, all)
                }
                Expr::Name(name) if arities.get(&name).is_some_and(|arity| *arity > 0) => {
                    Expr::Apply(name, vec![left])
                }
                // `a.r[x]` is the box join `(a.r)[x]`: the dot binds tighter
                // than the box (Alloy's precedence), unless `r` is a call.
                Expr::Apply(name, arguments) if !BUILTINS.contains(&name.as_str()) => {
                    arguments.into_iter().map(go).fold(
                        Expr::Binary(Binary::Join, Box::new(left), Box::new(Expr::Name(name))),
                        |joined, argument| {
                            Expr::Binary(Binary::Join, Box::new(argument), Box::new(joined))
                        },
                    )
                }
                right => Expr::Binary(Binary::Join, Box::new(left), Box::new(go(right))),
            }
        }
        Expr::Name(_) | Expr::Number(_) => expression,
        Expr::Block(expressions) => Expr::Block(expressions.into_iter().map(go).collect()),
        Expr::Unary(operator, child) => Expr::Unary(operator, Box::new(go(*child))),
        Expr::Binary(operator, left, right) => {
            Expr::Binary(operator, Box::new(go(*left)), Box::new(go(*right)))
        }
        Expr::Conditional(test, yes, no) => {
            Expr::Conditional(Box::new(go(*test)), Box::new(go(*yes)), Box::new(go(*no)))
        }
        Expr::Quantified(quantifier, declarations, body) => Expr::Quantified(
            quantifier,
            declarations
                .into_iter()
                .map(|declaration| Declaration {
                    domain: go(declaration.domain),
                    ..declaration
                })
                .collect(),
            Box::new(go(*body)),
        ),
    }
}

/// `sig A {...} { body }` is `all this: A | body`, where the fields of A and
/// of the signatures it extends mean `this.field` unless a quantifier inside
/// rebinds the name.
fn signature_fact(module: &Module, signature: &str, body: Expr) -> Expr {
    let mut owners = vec![signature.to_owned()];
    while let Some((Parent::Extends, parent)) = module
        .signatures
        .iter()
        .find(|candidate| candidate.name == *owners.last().unwrap())
        .and_then(|candidate| candidate.parent.clone())
    {
        if owners.contains(&parent) {
            break;
        }
        owners.push(parent);
    }
    let fields: BTreeSet<String> = module
        .fields
        .iter()
        .filter(|field| owners.contains(&field.owner))
        .map(|field| field.name.clone())
        .collect();
    Expr::Quantified(
        Quantifier::All,
        vec![Declaration {
            names: vec!["this".into()],
            domain: Expr::Name(signature.to_owned()),
            disjoint: false,
        }],
        Box::new(implicit_this(body, &fields)),
    )
}
fn implicit_this(expression: Expr, fields: &BTreeSet<String>) -> Expr {
    match expression {
        Expr::Name(name) if fields.contains(&name) => Expr::Binary(
            Binary::Join,
            Box::new(Expr::Name("this".into())),
            Box::new(Expr::Name(name)),
        ),
        Expr::Name(_) | Expr::Number(_) => expression,
        Expr::Apply(name, arguments) => Expr::Apply(
            name,
            arguments
                .into_iter()
                .map(|argument| implicit_this(argument, fields))
                .collect(),
        ),
        Expr::Block(expressions) => Expr::Block(
            expressions
                .into_iter()
                .map(|expression| implicit_this(expression, fields))
                .collect(),
        ),
        Expr::Unary(operator, child) => {
            Expr::Unary(operator, Box::new(implicit_this(*child, fields)))
        }
        Expr::Binary(operator, left, right) => Expr::Binary(
            operator,
            Box::new(implicit_this(*left, fields)),
            Box::new(implicit_this(*right, fields)),
        ),
        Expr::Conditional(test, yes, no) => Expr::Conditional(
            Box::new(implicit_this(*test, fields)),
            Box::new(implicit_this(*yes, fields)),
            Box::new(implicit_this(*no, fields)),
        ),
        Expr::Quantified(quantifier, declarations, body) => {
            let mut inner = fields.clone();
            let declarations = declarations
                .into_iter()
                .map(|declaration| {
                    let domain = implicit_this(declaration.domain, &inner);
                    for name in &declaration.names {
                        inner.remove(name);
                    }
                    Declaration {
                        domain,
                        ..declaration
                    }
                })
                .collect();
            Expr::Quantified(
                quantifier,
                declarations,
                Box::new(implicit_this(*body, &inner)),
            )
        }
    }
}

impl Parser {
    fn peek(&self) -> &str {
        self.tokens
            .get(self.position)
            .map(String::as_str)
            .unwrap_or("")
    }
    fn take(&mut self, token: &str) -> bool {
        if self.peek() != token {
            return false;
        }
        self.position += 1;
        true
    }
    fn expect(&mut self, token: &str) -> Result<(), Error> {
        if self.take(token) {
            Ok(())
        } else {
            Err(Error::new(
                ErrorKind::Syntax,
                format!(
                    "expected {token}, got {} at token {}",
                    self.peek(),
                    self.position
                ),
            ))
        }
    }
    fn name(&mut self) -> Result<String, Error> {
        let token = self.peek();
        let keywords = [
            "abstract",
            "after",
            "all",
            "always",
            "and",
            "as",
            "assert",
            "before",
            "but",
            "check",
            "disj",
            "else",
            "eventually",
            "exactly",
            "extends",
            "fact",
            "for",
            "fun",
            "historically",
            "iden",
            "iff",
            "implies",
            "in",
            "Int",
            "let",
            "lone",
            "module",
            "no",
            "none",
            "not",
            "once",
            "one",
            "open",
            "or",
            "pred",
            "private",
            "seq",
            "set",
            "sig",
            "some",
            "String",
            "sum",
            "univ",
            "var",
        ];
        if token.is_empty()
            || !token.as_bytes()[0].is_ascii_alphabetic() && !token.starts_with('_')
            || keywords.contains(&token)
        {
            return Err(Error::new(
                ErrorKind::Unsupported,
                format!("expected supported identifier, got {token}"),
            ));
        }
        let name = token.to_owned();
        self.position += 1;
        Ok(name)
    }
    fn number(&mut self) -> Result<usize, Error> {
        let result = self
            .peek()
            .parse()
            .map_err(|_| Error::new(ErrorKind::Syntax, "expected nonnegative scope"))?;
        self.position += 1;
        Ok(result)
    }
    /// A signature name in a field type, including the builtin Int and String.
    fn column(&mut self) -> Result<String, Error> {
        if ["Int", "String"].contains(&self.peek()) {
            let name = self.peek().to_owned();
            self.position += 1;
            Ok(name)
        } else {
            self.name()
        }
    }
    fn mult(&mut self, default: Mult) -> Mult {
        if self.take("one") {
            Mult::One
        } else if self.take("lone") {
            Mult::Lone
        } else if self.take("some") {
            Mult::Some
        } else if self.take("set") {
            Mult::Set
        } else {
            default
        }
    }
    fn module(mut self) -> Result<Module, Error> {
        let mut module = Module::default();
        while !self.peek().is_empty() {
            if self.take(";") {
                continue;
            }
            if ["sig", "one", "lone", "some", "abstract"].contains(&self.peek()) {
                let abstract_ = self.take("abstract");
                let mult = self.mult(Mult::Set);
                self.expect("sig")?;
                let mut owners = vec![self.name()?];
                while self.take(",") {
                    owners.push(self.name()?);
                }
                let parent = if self.take("extends") {
                    Some((Parent::Extends, self.name()?))
                } else if self.take("in") {
                    let parent = self.name()?;
                    if self.peek() == "+" {
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            "subset signatures of several parents",
                        ));
                    }
                    Some((Parent::In, parent))
                } else {
                    None
                };
                if abstract_ && matches!(parent, Some((Parent::In, _))) {
                    return Err(Error::new(ErrorKind::Syntax, "abstract subset signature"));
                }
                self.expect("{")?;
                let first = module.fields.len();
                while !self.take("}") {
                    let var = self.take("var");
                    let mut names = vec![self.name()?];
                    while self.take(",") {
                        names.push(self.name()?);
                    }
                    self.expect(":")?;
                    let explicit = ["one", "lone", "some", "set"].contains(&self.peek());
                    let field_mult = self.mult(Mult::One);
                    let mut columns = vec![self.column()?];
                    let mut arrows = Vec::new();
                    loop {
                        let left = ["one", "lone", "some", "set"].contains(&self.peek());
                        let start = self.position;
                        let left_mult = self.mult(Mult::Set);
                        if !self.take("->") {
                            if left {
                                self.position = start;
                            }
                            break;
                        }
                        let right_mult = self.mult(Mult::Set);
                        arrows.push((left_mult, right_mult));
                        columns.push(self.column()?);
                    }
                    if !arrows.is_empty() && explicit {
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            "multiplicity before an arrow field type",
                        ));
                    }
                    if arrows.len() > 2
                        || arrows.len() == 2
                            && arrows.iter().any(|arrow| *arrow != (Mult::Set, Mult::Set))
                    {
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            "arrow multiplicities beyond one arrow, or fields above arity four",
                        ));
                    }
                    let arrow = (arrows.len() == 1).then(|| arrows[0]);
                    for name in names {
                        module.fields.push(Field {
                            name,
                            owner: owners[0].clone(),
                            columns: columns.clone(),
                            mult: if arrows.is_empty() {
                                field_mult
                            } else {
                                Mult::Set
                            },
                            arrow,
                            var,
                        });
                    }
                    if self.take(",") {
                        continue;
                    }
                    if self.peek() != "}" {
                        return Err(Error::new(
                            ErrorKind::Unsupported,
                            "only named unary field ranges are supported",
                        ));
                    }
                }
                // Fields were declared once for the first name; repeat them for
                // the others of a multiple declaration.
                let declared: Vec<_> = module.fields[first..]
                    .iter()
                    .map(|field| {
                        (
                            field.name.clone(),
                            field.columns.clone(),
                            field.mult,
                            field.arrow,
                            field.var,
                        )
                    })
                    .collect();
                for owner in &owners[1..] {
                    for (name, columns, mult, arrow, var) in &declared {
                        module.fields.push(Field {
                            name: name.clone(),
                            owner: owner.clone(),
                            columns: columns.clone(),
                            mult: *mult,
                            arrow: *arrow,
                            var: *var,
                        });
                    }
                }
                let fact = if self.peek() == "{" {
                    Some(self.block()?)
                } else {
                    None
                };
                for owner in owners {
                    if let Some(fact) = &fact {
                        module.signature_facts.push((owner.clone(), fact.clone()));
                    }
                    module.signatures.push(Signature {
                        name: owner,
                        mult,
                        abstract_,
                        parent: parent.clone(),
                    });
                }
            } else if self.take("fact") {
                if self.peek() != "{" {
                    self.name()?;
                }
                module.facts.push(self.block()?);
            } else if self.peek() == "pred" || self.peek() == "fun" {
                let function = self.take("fun");
                if !function {
                    self.expect("pred")?;
                }
                let name = self.name()?;
                let params = if self.take("[") {
                    if self.take("]") {
                        Vec::new()
                    } else {
                        let params = self.declarations(true)?;
                        self.expect("]")?;
                        params
                    }
                } else {
                    Vec::new()
                };
                if function {
                    // The result type is read but not used for evaluation.
                    self.expect(":")?;
                    self.mult(Mult::One);
                    self.expression(0)?;
                }
                let body = if function {
                    self.expect("{")?;
                    let body = self.expression(0)?;
                    self.expect("}")?;
                    body
                } else {
                    self.block()?
                };
                let predicate = Predicate {
                    params,
                    body,
                    function,
                };
                if module.predicates.insert(name, predicate).is_some() {
                    return Err(Error::new(ErrorKind::Type, "duplicate predicate"));
                }
            } else if self.take("assert") {
                let name = self.name()?;
                let body = self.block()?;
                if module.assertions.insert(name, body).is_some() {
                    return Err(Error::new(ErrorKind::Type, "duplicate assertion"));
                }
            } else {
                let label = if self
                    .tokens
                    .get(self.position + 1)
                    .is_some_and(|token| token == ":")
                {
                    let label = self.name()?;
                    self.expect(":")?;
                    label
                } else {
                    format!("command-{}", module.commands.len())
                };
                let kind = if self.take("run") {
                    Kind::Run
                } else if self.take("check") {
                    Kind::Check
                } else {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        format!("paragraph {}", self.peek()),
                    ));
                };
                let body = if self.peek() == "{" {
                    self.block()?
                } else {
                    Expr::Name(self.name()?)
                };
                let scope = self.scope()?;
                let expect = if self.take("expect") {
                    Some(u32::try_from(self.number()?).map_err(|_| {
                        Error::new(ErrorKind::Syntax, "expect takes a small number")
                    })?)
                } else {
                    None
                };
                module.commands.push(RawCommand {
                    label,
                    kind,
                    body,
                    scope,
                    expect,
                });
            }
            DeclarationCounts {
                signatures: module.signatures.len(),
                fields: module.fields.len(),
                predicates_and_assertions: module.predicates.len() + module.assertions.len(),
                commands: module.commands.len(),
            }
            .check_limits()?;
        }
        Ok(module)
    }
    fn scope(&mut self) -> Result<RawScope, Error> {
        let mut scope = RawScope {
            overall: Some(3),
            entries: Vec::new(),
            bitwidth: 4,
            steps: None,
        };
        if !self.take("for") {
            return Ok(scope);
        }
        scope.overall = None;
        if !self.take("exactly") {
            let number = self.number()?;
            if self.take("but") {
                scope.overall = Some(number);
            } else if self.peek().is_empty()
                || [
                    "sig", "fact", "pred", "assert", "run", "check", "one", "lone", "some", ";",
                    "abstract", "expect",
                ]
                .contains(&self.peek())
                || self
                    .tokens
                    .get(self.position + 1)
                    .is_some_and(|token| token == ":")
            {
                scope.overall = Some(number);
                return Ok(scope);
            } else {
                self.position -= 1;
            }
        } else {
            self.position -= 1;
        }
        let mut seen_int = false;
        loop {
            let exact = self.take("exactly");
            let number = self.number()?;
            if self.take("Int") {
                if seen_int || exact {
                    return Err(Error::new(
                        ErrorKind::Scope,
                        "duplicate or exact integer bitwidth",
                    ));
                }
                scope.bitwidth = number;
                seen_int = true;
            } else if self.take("steps") {
                if scope.steps.is_some() || exact {
                    return Err(Error::new(ErrorKind::Scope, "duplicate or exact steps"));
                }
                scope.steps = Some(number);
            } else {
                scope.entries.push((self.name()?, number, exact));
            }
            if !self.take(",") {
                break;
            }
        }
        // Only steps or Int given: Alloy keeps the default scope of 3
        // (review of #102).
        if scope.overall.is_none() && scope.entries.is_empty() {
            scope.overall = Some(3);
        }
        Ok(scope)
    }
    fn block(&mut self) -> Result<Expr, Error> {
        self.expect("{")?;
        let mut expressions = Vec::new();
        while !self.take("}") {
            if self.peek().is_empty() {
                return Err(Error::new(ErrorKind::Syntax, "unterminated block"));
            }
            expressions.push(self.expression(0)?);
        }
        Ok(Expr::Block(expressions))
    }
    /// `[disj] names: domain, ...`. Parameters take only the default `one`
    /// multiplicity; quantifier domains are plain expressions.
    fn declarations(&mut self, parameters: bool) -> Result<Vec<Declaration>, Error> {
        let mut declarations = Vec::new();
        loop {
            let disjoint = self.take("disj");
            let mut names = vec![self.name()?];
            while self.take(",") {
                names.push(self.name()?);
            }
            self.expect(":")?;
            if parameters {
                if ["set", "lone", "some"].contains(&self.peek()) {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        "parameters other than one",
                    ));
                }
                self.take("one");
            }
            let domain = self.expression(0)?;
            declarations.push(Declaration {
                names,
                domain,
                disjoint,
            });
            if !self.take(",") {
                break;
            }
        }
        Ok(declarations)
    }
    fn declaration_ahead(&self) -> bool {
        let mut position = self.position;
        if self
            .tokens
            .get(position)
            .is_some_and(|token| token == "disj")
        {
            position += 1;
        }
        loop {
            let Some(name) = self.tokens.get(position) else {
                return false;
            };
            if !name.as_bytes()[0].is_ascii_alphabetic() && !name.starts_with('_') {
                return false;
            }
            position += 1;
            match self.tokens.get(position).map(String::as_str) {
                Some(":") => return true,
                Some(",") => position += 1,
                _ => return false,
            }
        }
    }
    fn expression(&mut self, minimum: u8) -> Result<Expr, Error> {
        let start = self.position;
        self.depth += 1;
        if self.depth > 48 {
            return Err(Error::new(
                ErrorKind::Resource,
                "expression nesting exceeds 48",
            ));
        }
        let mut left = if self.take("(") {
            let inner = self.expression(0)?;
            self.expect(")")?;
            inner
        } else if self.peek() == "{" {
            self.block()?
        } else if ["all", "no", "some", "one", "lone"].contains(&self.peek()) {
            let word = self.peek().to_owned();
            self.position += 1;
            if self.declaration_ahead() {
                let quantifier = match word.as_str() {
                    "all" => Quantifier::All,
                    "no" => Quantifier::No,
                    "some" => Quantifier::Some,
                    "one" => Quantifier::One,
                    _ => Quantifier::Lone,
                };
                let declarations = self.declarations(false)?;
                self.expect("|")?;
                Expr::Quantified(quantifier, declarations, Box::new(self.expression(0)?))
            } else {
                let operator = match word.as_str() {
                    "no" => Unary::No,
                    "some" => Unary::Some,
                    "one" => Unary::One,
                    "lone" => Unary::Lone,
                    _ => return Err(Error::new(ErrorKind::Syntax, "all needs a declaration")),
                };
                Expr::Unary(operator, Box::new(self.expression(7)?))
            }
        } else if self.take("not") || self.take("!") {
            Expr::Unary(Unary::Not, Box::new(self.expression(5)?))
        } else if ["always", "eventually", "after"].contains(&self.peek()) {
            let operator = match self.peek() {
                "always" => Unary::Always,
                "eventually" => Unary::Eventually,
                _ => Unary::After,
            };
            self.position += 1;
            Expr::Unary(operator, Box::new(self.expression(5)?))
        } else if ["~", "^", "*"].contains(&self.peek()) {
            let operator = match self.peek() {
                "~" => Unary::Transpose,
                "^" => Unary::Closure,
                _ => Unary::Reflexive,
            };
            self.position += 1;
            Expr::Unary(operator, Box::new(self.expression(15)?))
        } else if self.peek().bytes().all(|byte| byte.is_ascii_digit()) && !self.peek().is_empty()
            || self.peek() == "-"
                && self.tokens.get(self.position + 1).is_some_and(|token| {
                    !token.is_empty() && token.bytes().all(|byte| byte.is_ascii_digit())
                })
        {
            let negative = self.take("-");
            let value: i64 = self
                .peek()
                .parse()
                .map_err(|_| Error::new(ErrorKind::Resource, "integer literal too large"))?;
            self.position += 1;
            Expr::Number(if negative { -value } else { value })
        } else if self.take("#") {
            Expr::Unary(Unary::Cardinality, Box::new(self.expression(14)?))
        } else if ["none", "univ", "iden", "Int", "String"].contains(&self.peek()) {
            let name = self.peek().to_owned();
            self.position += 1;
            Expr::Name(name)
        } else {
            Expr::Name(self.name()?)
        };
        loop {
            if self.position - start > 512 {
                return Err(Error::new(
                    ErrorKind::Resource,
                    "expression exceeds 512 tokens",
                ));
            }
            if self.take("'") {
                left = Expr::Unary(Unary::Prime, Box::new(left));
                continue;
            }
            if self.take("[") {
                let Expr::Name(name) = left else {
                    return Err(Error::new(
                        ErrorKind::Unsupported,
                        "box join of a compound expression",
                    ));
                };
                let mut arguments = Vec::new();
                if !self.take("]") {
                    loop {
                        arguments.push(self.expression(0)?);
                        if !self.take(",") {
                            break;
                        }
                    }
                    self.expect("]")?;
                }
                left = Expr::Apply(name, arguments);
                continue;
            }
            let (operator, precedence, right_associative) = match self.peek() {
                "or" | "||" => (Binary::Or, 1, false),
                "iff" | "<=>" => (Binary::Iff, 2, false),
                "implies" | "=>" => (Binary::Implies, 3, true),
                "and" | "&&" => (Binary::And, 4, false),
                "=" => (Binary::Equal, 6, false),
                "!=" => (Binary::NotEqual, 6, false),
                "in" => (Binary::In, 6, false),
                "<" => (Binary::Less, 6, false),
                ">" => (Binary::Greater, 6, false),
                "<=" | "=<" => (Binary::LessEqual, 6, false),
                ">=" => (Binary::GreaterEqual, 6, false),
                "!in" => (Binary::NotIn, 6, false),
                "not"
                    if self
                        .tokens
                        .get(self.position + 1)
                        .is_some_and(|token| token == "in") =>
                {
                    (Binary::NotIn, 6, false)
                }
                "+" => (Binary::Union, 8, false),
                "-" => (Binary::Difference, 8, false),
                "&" => (Binary::Intersection, 9, false),
                "->" => (Binary::Product, 10, true),
                "<:" => (Binary::Domain, 11, false),
                ":>" => (Binary::Range, 12, false),
                "." => (Binary::Join, 14, false),
                _ => break,
            };
            if precedence < minimum {
                break;
            }
            if self.take("not") {
                self.expect("in")?;
            } else {
                self.position += 1;
            }
            let right = self.expression(if right_associative {
                precedence
            } else {
                precedence + 1
            })?;
            left = if matches!(operator, Binary::Implies) && self.take("else") {
                Expr::Conditional(
                    Box::new(left),
                    Box::new(right),
                    Box::new(self.expression(precedence)?),
                )
            } else {
                Expr::Binary(operator, Box::new(left), Box::new(right))
            };
        }
        self.depth -= 1;
        Ok(left)
    }
}
