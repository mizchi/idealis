//! Translates Quint JSON IR (`quint compile --target json`) to TLA+ and a TLC configuration.
//!
//! Standard output uses only `Integers`, `Sequences`, `FiniteSets` and `TLC`.
//! When opt-in fold operators are emitted, TLC also needs `Apalache` on its module path.
//! Set folds pick elements with `CHOOSE x \in S: TRUE`, the order of
//! Apalache's TLC definition of `ApaFoldSet`; variants normally use
//! constructor-specific record fields. Quint's 0-based list indices become
//! TLA+'s 1-based ones. Constructs outside the subset are rejected, never
//! given another meaning.
mod alloy;
mod collections;
mod entry;
mod fold_shapes;
mod string_literal;
pub use alloy::{Bounds, OVERFLOW_LABEL, to_alloy};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub String);
impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
pub(crate) type Result<T> = std::result::Result<T, Error>;
pub(crate) fn unsupported<T>(what: impl fmt::Display) -> Result<T> {
    Err(Error(format!("unsupported Quint construct: {what}")))
}

/// Which definitions to check.
#[derive(Debug, Clone)]
pub struct Options {
    pub init: String,
    pub step: String,
    pub invariants: Vec<String>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            init: "init".into(),
            step: "step".into(),
            invariants: Vec::new(),
        }
    }
}

/// A TLA+ module and its TLC configuration.
#[derive(Debug, Clone)]
pub struct Translation {
    pub source: String,
    pub config: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FoldOperators {
    #[default]
    Standard,
    Apalache,
}

pub fn translate_entry(ir: &str, options: &Options) -> Result<Translation> {
    translate_entry_with_folds(ir, options, FoldOperators::Standard)
}

pub fn translate_entry_with_folds(
    ir: &str,
    options: &Options,
    folds: FoldOperators,
) -> Result<Translation> {
    let ir = parse_ir(ir)?;
    let linked = entry::link(&ir, options)?;
    emit_module(
        &linked.main,
        &linked.declarations,
        &linked.options,
        Some(&linked.order),
        folds,
    )
}

fn parse_ir(ir: &str) -> Result<Value> {
    let ir: Value = serde_json::from_str(ir).map_err(|error| Error(format!("IR JSON: {error}")))?;
    if let Some(errors) = ir["errors"].as_array()
        && !errors.is_empty()
    {
        return Err(Error(format!("Quint reported {} errors", errors.len())));
    }
    Ok(ir)
}

pub fn translate(ir: &str, options: &Options) -> Result<Translation> {
    let ir = parse_ir(ir)?;
    let main = ir["main"]
        .as_str()
        .ok_or_else(|| Error("IR without a main module".into()))?;
    let module = ir["modules"]
        .as_array()
        .and_then(|modules| modules.iter().find(|module| module["name"] == main))
        .ok_or_else(|| Error(format!("main module {main} not in the IR")))?;
    emit_module(
        main,
        module["declarations"].as_array().map_or(&[], Vec::as_slice),
        options,
        None,
        FoldOperators::Standard,
    )
}

fn emit_module(
    main: &str,
    declarations: &[Value],
    options: &Options,
    dependency_order: Option<&[String]>,
    folds: FoldOperators,
) -> Result<Translation> {
    let mut variables = Vec::new();
    let mut definitions = BTreeMap::new();
    for declaration in declarations {
        match declaration["kind"].as_str() {
            Some("var") => {
                let name = text(&declaration["name"])?;
                reserved(name)?;
                variables.push(name.to_owned());
            }
            Some("def") => {
                let name = text(&declaration["name"])?;
                // Quint's own aliases for the entry points; namespaced
                // definitions of a flattened import are kept.
                if dependency_order.is_none() && name.starts_with("q::") {
                    continue;
                }
                reserved(name)?;
                if let Some(qualifier @ ("temporal" | "run")) = declaration["qualifier"].as_str() {
                    return unsupported(format!("{qualifier} definition {name}"));
                }
                definitions.insert(name.to_owned(), declaration.clone());
            }
            Some("typedef") => {}
            Some(other) => return unsupported(format!("declaration {other}")),
            None => return Err(Error("declaration without kind".into())),
        }
    }
    for name in [&options.init, &options.step]
        .into_iter()
        .chain(&options.invariants)
    {
        if !definitions.contains_key(name) {
            return Err(Error(format!("definition {name} not found")));
        }
    }
    // Distinct Quint names must stay distinct in TLA+ (issue #105).
    let mut lowered: BTreeMap<String, &str> = BTreeMap::new();
    for name in variables.iter().chain(definitions.keys()) {
        if let Some(other) = lowered.insert(identifier(name), name) {
            return unsupported(format!(
                "names {other} and {name} collide as {}",
                identifier(name)
            ));
        }
    }
    let globals: BTreeSet<String> = variables
        .iter()
        .cloned()
        .chain(definitions.keys().cloned())
        .collect();
    let mut emitter = Emitter {
        globals: &globals,
        definitions: &definitions,
        lowered_globals: &lowered,
        folds,
        shared_unit_layout: dependency_order.is_none()
            && definitions
                .values()
                .all(|definition| uses_only_unit_variants(&definition["expr"])),
        scopes: Vec::new(),
        fold_literals: Default::default(),
        fresh: 0,
        initial: false,
        initial_helpers: dependency_order.map(|_| InitialHelpers::default()),
    };
    if emitter.folds == FoldOperators::Apalache {
        if identifier(main) == "Apalache" {
            return unsupported("a module named Apalache cannot import Apalache fold operators");
        }
        if APALACHE_EXPORTS
            .iter()
            .any(|&name| lowered.contains_key(name))
            || !emitter.fold_name_literals().is_empty()
        {
            emitter.folds = FoldOperators::Standard;
        }
    }
    let mut emitted = BTreeMap::new();
    for (name, declaration) in &definitions {
        emitted.insert(name.clone(), emitter.definition(name, declaration)?);
    }
    // TLA+'s Init is a predicate over unprimed variables; Quint's init
    // assigns them. The init action keeps its transition form for any step
    // that calls it, and the configuration's INIT is this separate
    // predicate (review of #102).
    emitter.initial = true;
    let initial = emitter.expression(&definitions[&options.init]["expr"])?;
    let ordered = match dependency_order {
        Some(names) => names.to_vec(),
        None => order(&definitions)?,
    };
    let mut initial_definitions = Vec::new();
    if emitter.initial_helpers.is_some() {
        for name in ordered.iter().rev() {
            if let Some(alias) = emitter
                .initial_helpers
                .as_ref()
                .and_then(|h| h.names.get(name))
                .cloned()
            {
                initial_definitions.push(emitter.definition(&alias, &definitions[name])?);
            }
        }
    }
    let extension = match emitter.folds {
        FoldOperators::Standard => "",
        FoldOperators::Apalache => ", Apalache",
    };
    let mut source = format!(
        "---- MODULE {} ----\nEXTENDS Integers, Sequences, FiniteSets, TLC{extension}\n",
        identifier(main)
    );
    if !variables.is_empty() {
        let names: Vec<String> = variables.iter().map(|name| identifier(name)).collect();
        source.push_str(&format!("VARIABLES {}\n", names.join(", ")));
    }
    for name in ordered {
        source.push_str(&emitted[&name]);
        source.push('\n');
    }
    for definition in initial_definitions.into_iter().rev() {
        source.push_str(&definition);
        source.push('\n');
    }
    source.push_str(&format!("{INITIAL} == {initial}\n"));
    source.push_str("====\n");
    let mut config = format!("INIT {INITIAL}\nNEXT {}\n", identifier(&options.step));
    for invariant in &options.invariants {
        config.push_str(&format!("INVARIANT {}\n", identifier(invariant)));
    }
    Ok(Translation { source, config })
}

const APALACHE_EXPORTS: &[&str] = &[
    ":=",
    "Gen",
    "Guess",
    "SetAsFun",
    "MkSeq",
    "FunAsSeq",
    "Skolem",
    "Expand",
    "ConstCardinality",
    "ApaFoldSet",
    "ApaFoldSeqLeft",
    "Repeat",
];

/// The predicate the TLC configuration's INIT names.
const INITIAL: &str = "q_init";

/// Generated names begin with `q_`; a Quint name with that prefix could
/// collide with one, so it is refused.
fn reserved(name: &str) -> Result<()> {
    if name.starts_with("q_") {
        return unsupported(format!(
            "name {name}: the q_ prefix is reserved for generated names"
        ));
    }
    Ok(())
}

pub(crate) fn text(value: &Value) -> Result<&str> {
    value
        .as_str()
        .ok_or_else(|| Error(format!("expected a string, got {value}")))
}
/// A TLA+ identifier for a Quint name.
fn identifier(name: &str) -> String {
    name.replace("::", "_")
}

fn uses_only_unit_variants(value: &Value) -> bool {
    match value {
        Value::Object(_) if value["opcode"] == "variant" => {
            let payload = &value["args"][1];
            payload["kind"] == "app"
                && payload["opcode"] == "Tup"
                && payload["args"].as_array().is_some_and(Vec::is_empty)
        }
        Value::Object(fields) => fields.values().all(uses_only_unit_variants),
        Value::Array(elements) => elements.iter().all(uses_only_unit_variants),
        _ => true,
    }
}

fn variant_field(label: &str) -> String {
    use std::fmt::Write;

    let mut field = String::from("qv_");
    for byte in label.bytes() {
        write!(field, "{byte:02x}").expect("writing to a String");
    }
    field
}

/// Definitions in an order where each one follows the ones it uses.
fn order(definitions: &BTreeMap<String, Value>) -> Result<Vec<String>> {
    /// Global names used by `value`, leaving out lambda parameters and
    /// `let` names bound around the use (issue #105).
    fn uses(
        value: &Value,
        names: &BTreeMap<String, Value>,
        bound: &BTreeSet<String>,
        found: &mut BTreeSet<String>,
    ) {
        match value {
            Value::Object(object) => {
                let kind = object.get("kind").and_then(Value::as_str);
                let global = |name: &str| names.contains_key(name) && !bound.contains(name);
                match kind {
                    Some("name") => {
                        if let Some(name) = object.get("name").and_then(Value::as_str)
                            && global(name)
                        {
                            found.insert(name.to_owned());
                        }
                    }
                    Some("lambda") => {
                        let mut inner = bound.clone();
                        for param in object
                            .get("params")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                        {
                            if let Some(name) = param["name"].as_str() {
                                inner.insert(name.to_owned());
                            }
                        }
                        if let Some(body) = object.get("expr") {
                            uses(body, names, &inner, found);
                        }
                        return;
                    }
                    Some("let") => {
                        let definition = &object["opdef"];
                        uses(&definition["expr"], names, bound, found);
                        let mut inner = bound.clone();
                        if let Some(name) = definition["name"].as_str() {
                            inner.insert(name.to_owned());
                        }
                        if let Some(body) = object.get("expr") {
                            uses(body, names, &inner, found);
                        }
                        return;
                    }
                    Some("app") => {
                        if let Some(opcode) = object.get("opcode").and_then(Value::as_str)
                            && global(opcode)
                        {
                            found.insert(opcode.to_owned());
                        }
                    }
                    _ => {}
                }
                for child in object.values() {
                    uses(child, names, bound, found);
                }
            }
            Value::Array(values) => values
                .iter()
                .for_each(|child| uses(child, names, bound, found)),
            _ => {}
        }
    }
    let mut pending: BTreeMap<String, BTreeSet<String>> = definitions
        .iter()
        .map(|(name, declaration)| {
            let mut found = BTreeSet::new();
            uses(
                &declaration["expr"],
                definitions,
                &BTreeSet::new(),
                &mut found,
            );
            found.remove(name);
            (name.clone(), found)
        })
        .collect();
    let mut ordered = Vec::new();
    while !pending.is_empty() {
        let ready: Vec<String> = pending
            .iter()
            .filter(|(_, uses)| uses.iter().all(|name| !pending.contains_key(name)))
            .map(|(name, _)| name.clone())
            .collect();
        if ready.is_empty() {
            return unsupported("recursive definitions");
        }
        for name in ready {
            pending.remove(&name);
            ordered.push(name);
        }
    }
    Ok(ordered)
}

#[derive(Default)]
struct InitialHelpers {
    names: BTreeMap<String, String>,
}

impl InitialHelpers {
    fn name(&mut self, action: &str) -> String {
        let next = self.names.len();
        self.names
            .entry(action.into())
            .or_insert_with(|| format!("q_entryInit{next}"))
            .clone()
    }
}

struct Emitter<'a> {
    globals: &'a BTreeSet<String>,
    definitions: &'a BTreeMap<String, Value>,
    lowered_globals: &'a BTreeMap<String, &'a str>,
    shared_unit_layout: bool,
    folds: FoldOperators,
    /// Emitting the initializer: assignments are unprimed equalities and
    /// the actions it calls are inlined.
    initial: bool,
    initial_helpers: Option<InitialHelpers>,
    /// Bound names (lambda, let, nondet) with their unique TLA+ names.
    scopes: Vec<(String, String)>,
    fold_literals: std::cell::OnceCell<BTreeSet<&'a str>>,
    fresh: usize,
}

fn formal_parameters(lambda: &Value, params: &[(String, String)]) -> Result<Vec<String>> {
    params
        .iter()
        .enumerate()
        .map(|(index, (_, tla))| {
            let annotation = &lambda["params"][index]["typeAnnotation"];
            if annotation["kind"] != "oper" {
                return Ok(tla.clone());
            }
            let Some(args) = annotation["args"].as_array() else {
                return unsupported("operator parameter without argument types");
            };
            if args.is_empty() || args.iter().any(|arg| arg["kind"] == "oper") {
                return unsupported("operator parameter with unsupported arity or arguments");
            }
            Ok(format!("{tla}({})", vec!["_"; args.len()].join(", ")))
        })
        .collect()
}

impl Emitter<'_> {
    fn definition(&mut self, name: &str, declaration: &Value) -> Result<String> {
        let expression = &declaration["expr"];
        if expression["kind"] == "lambda" {
            let (params, body) = self.lambda(expression)?;
            let tla_params = formal_parameters(expression, &params)?;
            let mark = self.scopes.len();
            self.scopes.extend(params);
            let body = self.expression(body);
            self.scopes.truncate(mark);
            return Ok(format!(
                "{}({}) == {}",
                identifier(name),
                tla_params.join(", "),
                body?
            ));
        }
        Ok(format!(
            "{} == {}",
            identifier(name),
            self.expression(expression)?
        ))
    }
    /// A lambda's parameters with fresh TLA+ names, and its body.
    fn lambda<'v>(&mut self, lambda: &'v Value) -> Result<(Vec<(String, String)>, &'v Value)> {
        if lambda["kind"] != "lambda" {
            return unsupported("an operator argument that is not a lambda");
        }
        let params = lambda["params"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|param| {
                let name = text(&param["name"])?.to_owned();
                Ok((name.clone(), self.bound(&name)))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok((params, &lambda["expr"]))
    }
    fn bound(&mut self, name: &str) -> String {
        let stem: String = name
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .collect();
        loop {
            self.fresh += 1;
            let name = format!("q_{stem}_{}", self.fresh);
            if !self.lowered_globals.contains_key(&name) {
                return name;
            }
        }
    }
    /// Emits `body` with one lambda's parameters bound to TLA+ expressions.
    fn apply(&mut self, lambda: &Value, arguments: &[String]) -> Result<String> {
        let (params, body) = self.lambda(lambda)?;
        if params.len() != arguments.len() {
            return Err(Error(format!(
                "lambda takes {} parameters, given {}",
                params.len(),
                arguments.len()
            )));
        }
        let bindings: Vec<String> = params
            .iter()
            .zip(arguments)
            .map(|((_, tla), argument)| format!("{tla} == {argument}"))
            .collect();
        let mark = self.scopes.len();
        self.scopes.extend(params);
        let body = self.expression(body);
        self.scopes.truncate(mark);
        Ok(format!("(LET {} IN {})", bindings.join("  "), body?))
    }
    /// A set comprehension or quantifier over one lambda parameter.
    fn binder(&mut self, set: &Value, lambda: &Value) -> Result<(String, String, String)> {
        let set = self.expression(set)?;
        if lambda["kind"] == "name" {
            let operator = text(&lambda["name"])?;
            if self.scopes.iter().any(|(name, _)| name == operator) {
                return unsupported("a local operator passed to a set operator");
            }
            let definition = self
                .definitions
                .get(operator)
                .ok_or_else(|| Error(format!("unknown set operator argument {operator}")))?;
            let parameters = &definition["expr"]["params"];
            if definition["expr"]["kind"] != "lambda"
                || !parameters.as_array().is_some_and(|args| args.len() == 1)
                || !matches!(definition["qualifier"].as_str(), Some("def" | "puredef"))
            {
                return unsupported(format!(
                    "set operator argument {operator} is not a unary definition"
                ));
            }
            let bound = self.bound("element");
            return Ok((
                bound.clone(),
                set,
                format!("{}({bound})", identifier(operator)),
            ));
        }
        let (params, body) = self.lambda(lambda)?;
        let [(name, tla)] = params.as_slice() else {
            return unsupported("a set operator lambda with several parameters");
        };
        let (name, tla) = (name.clone(), tla.clone());
        self.scopes.push((name, tla.clone()));
        let body = self.expression(body);
        self.scopes.pop();
        Ok((tla, set, body?))
    }

    fn expression(&mut self, expression: &Value) -> Result<String> {
        match expression["kind"].as_str() {
            Some("int") => Ok(match &expression["value"] {
                Value::Number(number) => {
                    let value = number.to_string();
                    if value.starts_with('-') {
                        format!("({value})")
                    } else {
                        value
                    }
                }
                Value::String(value) => value.clone(),
                other => return Err(Error(format!("integer literal {other}"))),
            }),
            Some("bool") => Ok(if expression["value"] == true {
                "TRUE".into()
            } else {
                "FALSE".into()
            }),
            Some("str") => string_literal::encode(text(&expression["value"])?, "string value"),
            Some("name") => {
                let name = text(&expression["name"])?;
                if let Some((_, tla)) = self.scopes.iter().rev().find(|(quint, _)| quint == name) {
                    return Ok(tla.clone());
                }
                if self.initial
                    && let Some(definition) = self.definitions.get(name)
                    && definition["qualifier"] == "action"
                {
                    if let Some(helpers) = &mut self.initial_helpers {
                        return Ok(helpers.name(name));
                    }
                    let callers = std::mem::take(&mut self.scopes);
                    let inlined = self.expression(&definition["expr"]);
                    self.scopes = callers;
                    return Ok(format!("({})", inlined?));
                }
                if self.globals.contains(name) {
                    return Ok(identifier(name));
                }
                match name {
                    "Bool" => Ok("BOOLEAN".into()),
                    "Int" => Ok("Int".into()),
                    "Nat" => Ok("Nat".into()),
                    _ => Err(Error(format!("unresolved name {name}"))),
                }
            }
            Some("app") => self.application(expression),
            Some("let") => self.let_in(expression),
            Some("lambda") => unsupported("a lambda outside an operator argument"),
            Some(other) => unsupported(format!("expression {other}")),
            None => Err(Error("expression without kind".into())),
        }
    }

    fn shared_choice(&self, choice: &str, mut body: &Value) -> bool {
        fn names<'a>(term: &'a Value, found: &mut BTreeSet<&'a str>) {
            match term["kind"].as_str() {
                Some("name") => {
                    if let Some(name) = term["name"].as_str() {
                        found.insert(name);
                    }
                }
                Some("app") => {
                    if let Some(args) = term["args"].as_array() {
                        for item in args {
                            names(item, found);
                        }
                    }
                }
                _ => {}
            }
        }
        if self.initial || self.initial_helpers.is_none() || self.folds != FoldOperators::Apalache {
            return false;
        }
        let mut values = Vec::new();
        while body["kind"] == "let" && body["opdef"]["qualifier"] == "val" {
            let Some(name) = body["opdef"]["name"].as_str() else {
                return false;
            };
            values.push((name, &body["opdef"]["expr"]));
            body = &body["expr"];
        }
        if values.len() < 2 || body["kind"] != "app" || body["opcode"] != "actionAll" {
            return false;
        }
        let Some(terms) = body["args"].as_array() else {
            return false;
        };
        if terms.len() < 2
            || terms
                .iter()
                .any(|t| t["kind"] != "app" || t["opcode"] != "assign")
        {
            return false;
        }
        let mut assigned = BTreeSet::new();
        names(body, &mut assigned);
        let mut nested = BTreeSet::new();
        for (name, value) in values.into_iter().rev() {
            if !assigned.contains(name) {
                continue;
            }
            let mut inputs = BTreeSet::new();
            names(value, &mut inputs);
            if nested.contains(name) && inputs.contains(choice) {
                return true;
            }
            nested.extend(inputs);
        }
        false
    }
    fn let_in(&mut self, expression: &Value) -> Result<String> {
        let definition = &expression["opdef"];
        let name = text(&definition["name"])?.to_owned();
        let tla = self.bound(&name);
        if definition["qualifier"] == "nondet" {
            let value = &definition["expr"];
            if value["kind"] != "app" || value["opcode"] != "oneOf" {
                return unsupported("nondet without oneOf");
            }
            let set = self.expression(&value["args"][0])?;
            if self.shared_choice(&name, &expression["expr"]) {
                let parameter = self.bound(&name);
                let action = self.bound("choice");
                self.scopes.push((name, parameter.clone()));
                let body = self.expression(&expression["expr"]);
                self.scopes.pop();
                let body = body?;
                return Ok(format!(
                    "(\\E {tla} \\in {set}: (LET {action}({parameter}) == {body} IN ({action}({tla}) /\\ UNCHANGED <<>>)))"
                ));
            }
            self.scopes.push((name, tla.clone()));
            let body = self.expression(&expression["expr"]);
            self.scopes.pop();
            return Ok(format!("(\\E {tla} \\in {set}: {})", body?));
        }
        {
            let mark = self.scopes.len();
            let mut values = vec![self.let_value(definition, &tla)?];
            self.scopes.push((name, tla));
            let mut body = &expression["expr"];
            while self.initial_helpers.is_some()
                && body["kind"] == "let"
                && body["opdef"]["qualifier"] != "nondet"
            {
                let def = &body["opdef"];
                let name = text(&def["name"])?.to_owned();
                let tla = self.bound(&name);
                values.push(self.let_value(def, &tla)?);
                self.scopes.push((name, tla));
                body = &body["expr"];
            }
            let body = self.expression(body);
            self.scopes.truncate(mark);
            Ok(format!("(LET {} IN {})", values.join("  "), body?))
        }
    }

    fn let_value(&mut self, definition: &Value, tla: &str) -> Result<String> {
        let value = if definition["expr"]["kind"] == "lambda" {
            let (params, body) = self.lambda(&definition["expr"])?;
            let tla_params = formal_parameters(&definition["expr"], &params)?;
            let mark = self.scopes.len();
            self.scopes.extend(params);
            let body = self.expression(body);
            self.scopes.truncate(mark);
            format!("{tla}({}) == {}", tla_params.join(", "), body?)
        } else {
            format!("{tla} == {}", self.expression(&definition["expr"])?)
        };
        Ok(value)
    }

    fn operator_arguments(&mut self, opcode: &str, arguments: &[Value]) -> Result<Vec<String>> {
        arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| self.operator_argument(opcode, index, argument))
            .collect()
    }

    fn operator_argument(
        &mut self,
        opcode: &str,
        index: usize,
        argument: &Value,
    ) -> Result<String> {
        if argument["kind"] != "lambda" {
            return self.expression(argument);
        }
        if self.scopes.iter().any(|(name, _)| name == opcode) {
            return unsupported("an inline operator passed to a local binding");
        }
        let Some(definition) = self.definitions.get(opcode) else {
            return unsupported("an unresolved higher-order operator");
        };
        let formal = &definition["expr"]["params"][index]["typeAnnotation"];
        if formal["kind"] != "oper" {
            return unsupported("an inline operator without an operator parameter");
        }
        let expected = formal["args"].as_array().map(Vec::len);
        let (params, body) = self.lambda(argument)?;
        if params.is_empty() || Some(params.len()) != expected {
            return unsupported("operator argument arity mismatch");
        }
        let names = params
            .iter()
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        let mark = self.scopes.len();
        self.scopes.extend(params);
        let result = self.expression(body);
        self.scopes.truncate(mark);
        Ok(format!("LAMBDA {names}: {}", result?))
    }

    fn application(&mut self, expression: &Value) -> Result<String> {
        let opcode = text(&expression["opcode"])?;
        let arguments = expression["args"].as_array().cloned().unwrap_or_default();
        if self.initial
            && !self.scopes.iter().any(|(quint, _)| quint == opcode)
            && let Some(definition) = self.definitions.get(opcode)
            && definition["qualifier"] == "action"
        {
            let takes_operator = definition["expr"]["params"]
                .as_array()
                .is_some_and(|params| params.iter().any(|p| p["typeAnnotation"]["kind"] == "oper"));
            if takes_operator {
                self.initial_helpers
                    .get_or_insert_with(InitialHelpers::default);
            }
            let values = self.operator_arguments(opcode, &arguments)?;
            if let Some(helpers) = &mut self.initial_helpers {
                let alias = helpers.name(opcode);
                return Ok(format!("{alias}({})", values.join(", ")));
            }
            let lambda = definition["expr"].clone();
            // The body sees its parameters and the globals, never the
            // caller's local bindings (issue #105).
            let callers = std::mem::take(&mut self.scopes);
            let inlined = self.apply(&lambda, &values);
            self.scopes = callers;
            return inlined;
        }
        // A user operator applied to arguments.
        if self.globals.contains(opcode) || self.scopes.iter().any(|(quint, _)| quint == opcode) {
            let target = self
                .scopes
                .iter()
                .rev()
                .find(|(quint, _)| quint == opcode)
                .map_or_else(|| identifier(opcode), |(_, tla)| tla.clone());
            let values = self.operator_arguments(opcode, &arguments)?;
            return Ok(format!("{target}({})", values.join(", ")));
        }
        let at = |index: usize| -> Result<&Value> {
            arguments
                .get(index)
                .ok_or_else(|| Error(format!("{opcode} needs argument {index}")))
        };
        let binary = |emitter: &mut Self, operator: &str| -> Result<String> {
            let left = emitter.expression(at(0)?)?;
            let right = emitter.expression(at(1)?)?;
            Ok(format!("({left} {operator} {right})"))
        };
        Ok(match opcode {
            "and" | "or" | "actionAll" | "actionAny" => {
                let values = self.all(&arguments)?;
                let (operator, empty) = if matches!(opcode, "and" | "actionAll") {
                    ("/\\", "TRUE")
                } else {
                    ("\\/", "FALSE")
                };
                if values.is_empty() {
                    empty.to_owned()
                } else {
                    format!("({})", values.join(&format!(" {operator} ")))
                }
            }
            "not" => format!("(~{})", self.expression(at(0)?)?),
            "implies" => binary(self, "=>")?,
            "iff" => binary(self, "<=>")?,
            "eq" => binary(self, "=")?,
            "neq" => binary(self, "#")?,
            "ite" if self.initial_helpers.is_some() => {
                let mut chain = format!(
                    "(IF {} THEN {} ELSE ",
                    self.expression(at(0)?)?,
                    self.expression(at(1)?)?
                );
                let mut tail = at(2)?;
                while tail["kind"] == "app" && tail["opcode"] == "ite" {
                    let [test, yes, no] = tail["args"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default()
                    else {
                        return Err(Error("ite must have three arguments".into()));
                    };
                    chain.push_str(&format!(
                        "IF {} THEN {} ELSE ",
                        self.expression(test)?,
                        self.expression(yes)?
                    ));
                    tail = no;
                }
                chain.push_str(&self.expression(tail)?);
                chain.push(')');
                chain
            }
            "ite" => format!(
                "(IF {} THEN {} ELSE {})",
                self.expression(at(0)?)?,
                self.expression(at(1)?)?,
                self.expression(at(2)?)?
            ),
            "iadd" => binary(self, "+")?,
            "isub" => binary(self, "-")?,
            "imul" => binary(self, "*")?,
            // Quint truncates toward zero and the remainder takes the
            // dividend's sign; TLA+'s \div and % floor (review of #102).
            "idiv" | "imod" => {
                let left = self.expression(at(0)?)?;
                let right = self.expression(at(1)?)?;
                self.fresh += 1;
                let id = self.fresh;
                let (a, b, q) = (
                    format!("q_a_{id}"),
                    format!("q_b_{id}"),
                    format!("q_q_{id}"),
                );
                let magnitude = format!(
                    "(IF {a} < 0 THEN -{a} ELSE {a}) \\div (IF {b} < 0 THEN -{b} ELSE {b})"
                );
                let quotient =
                    format!("IF ({a} < 0) = ({b} < 0) THEN {magnitude} ELSE -({magnitude})");
                let result = if opcode == "idiv" {
                    q.clone()
                } else {
                    format!("{a} - {q} * {b}")
                };
                format!("(LET {a} == {left}  {b} == {right}  {q} == {quotient} IN {result})")
            }
            "ipow" => binary(self, "^")?,
            "iuminus" => format!("(-{})", self.expression(at(0)?)?),
            "ilt" => binary(self, "<")?,
            "ilte" => binary(self, "<=")?,
            "igt" => binary(self, ">")?,
            "igte" => binary(self, ">=")?,
            "assign" => {
                let target = &arguments
                    .first()
                    .ok_or_else(|| Error("assign without a variable".into()))?;
                let variable = text(&target["name"])?;
                let prime = if self.initial { "" } else { "'" };
                format!(
                    "({}{prime} = {})",
                    identifier(variable),
                    self.expression(at(1)?)?
                )
            }
            "Set" => format!("{{{}}}", self.all(&arguments)?.join(", ")),
            "contains" => {
                let set = self.expression(at(0)?)?;
                format!("({} \\in {set})", self.expression(at(1)?)?)
            }
            "in" => binary(self, "\\in")?,
            "union" => binary(self, "\\cup")?,
            "intersect" => binary(self, "\\cap")?,
            "exclude" => binary(self, "\\")?,
            "subseteq" => binary(self, "\\subseteq")?,
            "size" => format!("Cardinality({})", self.expression(at(0)?)?),
            "to" => binary(self, "..")?,
            "powerset" => format!("(SUBSET {})", self.expression(at(0)?)?),
            "flatten" => format!("(UNION {})", self.expression(at(0)?)?),
            "map" => {
                let (bound, set, body) = self.binder(at(0)?, at(1)?)?;
                format!("{{{body} : {bound} \\in {set}}}")
            }
            "select" => {
                let [sequence, predicate] = arguments.as_slice() else {
                    return Err(Error("malformed arguments to select".into()));
                };
                let (bound, sequence, body) = self.binder(sequence, predicate)?;
                format!("SelectSeq({sequence}, LAMBDA {bound}: {body})")
            }
            "filter" => {
                let (bound, set, body) = self.binder(at(0)?, at(1)?)?;
                format!("{{{bound} \\in {set} : {body}}}")
            }
            "exists" => {
                let (bound, set, body) = self.binder(at(0)?, at(1)?)?;
                format!("(\\E {bound} \\in {set} : {body})")
            }
            "forall" => {
                let (bound, set, body) = self.binder(at(0)?, at(1)?)?;
                format!("(\\A {bound} \\in {set} : {body})")
            }
            "tuples" | "indices" | "range" | "slice" | "replaceAt" | "Map" => {
                self.collection(opcode, &arguments)?
            }
            "fold" if let [collection, seed, lambda] = arguments.as_slice() => {
                self.set_fold(collection, seed, lambda)?
            }
            "fold" | "foldl" => self.fold(opcode == "fold", at(0)?, at(1)?, at(2)?)?,
            "List" | "Tup" => format!("<<{}>>", self.all(&arguments)?.join(", ")),
            "nth" => {
                let list = self.expression(at(0)?)?;
                format!("{list}[({}) + 1]", self.expression(at(1)?)?)
            }
            "item" => {
                let tuple = self.expression(at(0)?)?;
                format!("{tuple}[{}]", self.expression(at(1)?)?)
            }
            "length" => format!("Len({})", self.expression(at(0)?)?),
            "append" => format!(
                "Append({}, {})",
                self.expression(at(0)?)?,
                self.expression(at(1)?)?
            ),
            "concat" => binary(self, "\\o")?,
            "head" => format!("Head({})", self.expression(at(0)?)?),
            "tail" => format!("Tail({})", self.expression(at(0)?)?),
            "Rec" => {
                let mut fields = Vec::new();
                for pair in arguments.chunks(2) {
                    let [name, value] = pair else {
                        return Err(Error("Rec needs name/value pairs".into()));
                    };
                    fields.push(format!(
                        "{} |-> {}",
                        text(&name["value"])?,
                        self.expression(value)?
                    ));
                }
                format!("[{}]", fields.join(", "))
            }
            "field" => format!("{}.{}", self.expression(at(0)?)?, text(&at(1)?["value"])?),
            "with" => format!(
                "[{} EXCEPT !.{} = {}]",
                self.expression(at(0)?)?,
                text(&at(1)?["value"])?,
                self.expression(at(2)?)?
            ),
            "get" => {
                let map = self.expression(at(0)?)?;
                format!("{map}[{}]", self.expression(at(1)?)?)
            }
            "keys" => format!("(DOMAIN {})", self.expression(at(0)?)?),
            "set" => {
                let map = self.expression(at(0)?)?;
                let key = self.expression(at(1)?)?;
                let value = self.expression(at(2)?)?;
                let target = self.bound("map");
                let index = self.bound("key");
                format!(
                    "(LET {target} == {map}  {index} == {key} IN IF {index} \\in DOMAIN {target} \
                     THEN [{target} EXCEPT ![{index}] = {value}] ELSE Assert(FALSE, \"Quint set: non-existing key\"))"
                )
            }
            "put" => {
                let map = self.expression(at(0)?)?;
                let key = self.expression(at(1)?)?;
                let value = self.expression(at(2)?)?;
                self.fresh += 1;
                let bound = format!("q_key_{}", self.fresh);
                format!(
                    "[{bound} \\in (DOMAIN {map}) \\cup {{{key}}} |-> IF {bound} = {key} THEN {value} ELSE {map}[{bound}]]"
                )
            }
            "mapBy" => {
                let (bound, set, body) = self.binder(at(0)?, at(1)?)?;
                format!("[{bound} \\in {set} |-> {body}]")
            }
            "variant" => {
                let label = text(&at(0)?["value"])?;
                let payload = self.expression(at(1)?)?;
                if self.shared_unit_layout {
                    format!("[tag |-> {label:?}, value |-> {payload}]")
                } else {
                    format!("[{} |-> {payload}]", variant_field(label))
                }
            }
            "matchVariant" => self.match_variant(&arguments)?,
            other => return unsupported(format!("operator {other}")),
        })
    }
    fn match_variant(&mut self, arguments: &[Value]) -> Result<String> {
        if arguments.len() < 3 || arguments.len().is_multiple_of(2) {
            return Err(Error(
                "matchVariant needs a subject and label/handler pairs".into(),
            ));
        }
        let scrutinee = self.expression(&arguments[0])?;
        let subject = if self.shared_unit_layout {
            scrutinee.clone()
        } else {
            self.bound("variant")
        };
        let mut cases = Vec::new();
        let mut seen_labels = BTreeSet::new();
        let (arms, _) = arguments[1..].as_chunks::<2>();
        for [label, handler] in arms {
            let label = text(&label["value"])?;
            if !seen_labels.insert(label) {
                continue;
            }
            let (guard, payload) = if label == "_" {
                let guard = if cases.is_empty() {
                    format!("DOMAIN ({subject}) # {{}}")
                } else {
                    "OTHER".to_owned()
                };
                let payload = if self.shared_unit_layout {
                    format!("{subject}.value")
                } else {
                    let key = self.bound("variantKey");
                    format!("{subject}[CHOOSE {key} \\in (DOMAIN {subject}) : TRUE]")
                };
                (guard, payload)
            } else if self.shared_unit_layout {
                (
                    format!("{subject}.tag = {label:?}"),
                    format!("{subject}.value"),
                )
            } else {
                let field = variant_field(label);
                (
                    format!("{field:?} \\in (DOMAIN {subject})"),
                    format!("{subject}.{field}"),
                )
            };
            let body = self.apply(handler, &[payload])?;
            cases.push(format!("{guard} -> {body}"));
        }
        let matched = format!("(CASE {})", cases.join(" [] "));
        Ok(if self.shared_unit_layout {
            matched
        } else {
            format!("(LET {subject} == {scrutinee} IN {matched})")
        })
    }

    fn all(&mut self, arguments: &[Value]) -> Result<Vec<String>> {
        arguments
            .iter()
            .map(|argument| self.expression(argument))
            .collect()
    }
    /// `fold` (sets, elements in CHOOSE order) and `foldl` (lists, in order)
    /// as a recursive operator local to the expression.
    fn fold(
        &mut self,
        set: bool,
        collection: &Value,
        initial: &Value,
        lambda: &Value,
    ) -> Result<String> {
        let collection = self.expression(collection)?;
        let initial = self.expression(initial)?;
        if self.folds == FoldOperators::Apalache {
            let function = self.bound("nativeFold");
            let acc = self.bound("foldAcc");
            let element = self.bound("foldElement");
            let body = self.apply(lambda, &[acc.clone(), element.clone()])?;
            let fold = if set { "ApaFoldSet" } else { "ApaFoldSeqLeft" };
            return Ok(format!(
                "(LET {function}({acc}, {element}) == {body} IN {fold}({function}, {initial}, {collection}))"
            ));
        }
        let (operator, definition) = self.recursive_fold(set, lambda)?;
        Ok(format!(
            "(LET {definition} IN {operator}({initial}, {collection}))"
        ))
    }

    fn recursive_fold(&mut self, set: bool, lambda: &Value) -> Result<(String, String)> {
        self.fresh += 1;
        let id = self.fresh;
        let (operator, accumulator, rest, element) = (
            format!("q_fold_{id}"),
            format!("q_acc_{id}"),
            format!("q_rest_{id}"),
            format!("q_elem_{id}"),
        );
        let step = self.apply(lambda, &[accumulator.clone(), element.clone()])?;
        let (empty, pick, remaining) = if set {
            (
                "{}".to_owned(),
                format!("CHOOSE q_pick_{id} \\in {rest} : TRUE"),
                format!("{rest} \\ {{{element}}}"),
            )
        } else {
            (
                "<<>>".to_owned(),
                format!("Head({rest})"),
                format!("Tail({rest})"),
            )
        };
        let definition = format!(
            "RECURSIVE {operator}(_, _) {operator}({accumulator}, {rest}) == IF {rest} = {empty} THEN {accumulator} ELSE LET {element} == {pick} IN {operator}({step}, {remaining})"
        );
        Ok((operator, definition))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn module(declarations: Value) -> String {
        json!({"main": "M", "errors": [], "modules": [{"name": "M", "declarations": declarations}]})
            .to_string()
    }
    fn var(name: &str) -> Value {
        json!({"kind": "var", "name": name})
    }
    fn def(qualifier: &str, name: &str, expr: Value) -> Value {
        json!({"kind": "def", "qualifier": qualifier, "name": name, "expr": expr})
    }
    fn app(opcode: &str, args: Vec<Value>) -> Value {
        json!({"kind": "app", "opcode": opcode, "args": args})
    }
    fn name(name: &str) -> Value {
        json!({"kind": "name", "name": name})
    }
    fn int(value: i64) -> Value {
        json!({"kind": "int", "value": value})
    }
    fn string(value: &str) -> Value {
        json!({"kind": "str", "value": value})
    }
    fn lambda(params: &[&str], expr: Value) -> Value {
        let params: Vec<Value> = params.iter().map(|name| json!({"name": name})).collect();
        json!({"kind": "lambda", "params": params, "qualifier": "def", "expr": expr})
    }
    fn base(extra: Vec<Value>) -> Vec<Value> {
        let mut declarations = vec![
            var("x"),
            def("action", "init", app("assign", vec![name("x"), int(0)])),
            def("action", "step", app("assign", vec![name("x"), name("x")])),
        ];
        declarations.extend(extra);
        declarations
    }
    /// The TLA+ definition emitted for `val v = expr`.
    fn value(expr: Value) -> String {
        let translation = translate(
            &module(json!(base(vec![def("val", "v", expr)]))),
            &Options::default(),
        )
        .unwrap();
        translation
            .source
            .lines()
            .find_map(|line| line.strip_prefix("v == "))
            .unwrap()
            .to_owned()
    }

    #[test]
    fn module_and_config() {
        let translation = translate(
            &module(json!(base(vec![def(
                "val",
                "inv",
                app("igte", vec![name("x"), int(0)])
            )]))),
            &Options {
                invariants: vec!["inv".into()],
                ..Options::default()
            },
        )
        .unwrap();
        assert_eq!(
            translation.source,
            "---- MODULE M ----\nEXTENDS Integers, Sequences, FiniteSets, TLC\nVARIABLES x\n\
             init == (x' = 0)\ninv == (x >= 0)\nstep == (x' = x)\nq_init == (x = 0)\n====\n"
        );
        assert_eq!(
            translation.config,
            "INIT q_init\nNEXT step\nINVARIANT inv\n"
        );
    }

    #[test]
    fn list_indices_are_shifted_to_one() {
        assert_eq!(
            value(app("nth", vec![app("List", vec![int(5), int(6)]), int(0)])),
            "<<5, 6>>[(0) + 1]"
        );
    }

    #[test]
    fn negative_literals_are_parenthesized() {
        assert_eq!(value(app("iadd", vec![int(1), int(-2)])), "(1 + (-2))");
    }

    #[test]
    fn folds_start_from_the_initial_value() {
        let fold = value(app(
            "foldl",
            vec![
                app("List", vec![int(1)]),
                int(7),
                lambda(&["a", "e"], app("iadd", vec![name("a"), name("e")])),
            ],
        ));
        assert!(fold.contains("IN q_fold_1(7, <<1>>))"), "{fold}");
        assert!(fold.contains("THEN q_acc_1 ELSE"), "{fold}");
        assert!(
            fold.contains("Head(q_rest_1)") && fold.contains("Tail(q_rest_1)"),
            "{fold}"
        );
        let fold = value(app(
            "fold",
            vec![
                app("Set", vec![int(1)]),
                int(0),
                lambda(&["a", "e"], app("iadd", vec![name("a"), name("e")])),
            ],
        ));
        assert!(
            fold.contains("CHOOSE q_pick_1 \\in q_rest_1 : TRUE"),
            "{fold}"
        );
        assert!(fold.contains("q_rest_1 \\ {q_elem_1}"), "{fold}");
    }

    #[test]
    fn match_compares_tags() {
        let matched = value(app(
            "matchVariant",
            vec![
                app("variant", vec![string("A"), app("Tup", vec![])]),
                string("A"),
                lambda(&["_"], int(1)),
                string("_"),
                lambda(&["_"], int(2)),
            ],
        ));
        assert_eq!(
            matched,
            "(CASE [tag |-> \"A\", value |-> <<>>].tag = \"A\" -> (LET q__1 == [tag |-> \"A\", value |-> <<>>].value IN 1) [] OTHER -> (LET q__2 == [tag |-> \"A\", value |-> <<>>].value IN 2))"
        );
    }

    #[test]
    fn nondet_is_an_existential() {
        let step = json!({"kind": "let", "opdef": def("nondet", "s", app("oneOf", vec![app("Set", vec![int(1), int(2)])])), "expr": app("assign", vec![name("x"), name("s")])});
        let translation = translate(
            &module(json!(vec![
                var("x"),
                def("action", "init", app("assign", vec![name("x"), int(0)])),
                def("action", "step", step),
            ])),
            &Options::default(),
        )
        .unwrap();
        assert!(
            translation
                .source
                .contains("step == (\\E q_s_1 \\in {1, 2}: (x' = q_s_1))"),
            "{}",
            translation.source
        );
    }

    #[test]
    fn maps_and_records() {
        assert_eq!(value(app("get", vec![name("x"), int(1)])), "x[1]");
        assert_eq!(
            value(app("put", vec![name("x"), int(1), int(2)])),
            "[q_key_1 \\in (DOMAIN x) \\cup {1} |-> IF q_key_1 = 1 THEN 2 ELSE x[q_key_1]]"
        );
        assert_eq!(
            value(app("with", vec![name("x"), string("a"), int(3)])),
            "[x EXCEPT !.a = 3]"
        );
        assert_eq!(value(app("Rec", vec![string("a"), int(1)])), "[a |-> 1]");
    }

    #[test]
    fn unsupported_constructs_are_rejected() {
        let rejected = |declarations: Vec<Value>| {
            translate(&module(json!(declarations)), &Options::default()).unwrap_err()
        };
        assert!(
            rejected(base(vec![json!({"kind": "const", "name": "N"})]))
                .0
                .contains("const")
        );
        assert!(
            rejected(base(vec![def("temporal", "live", name("x"))]))
                .0
                .contains("temporal")
        );
        assert!(
            rejected(base(vec![def("val", "v", app("always", vec![name("x")]))]))
                .0
                .contains("operator always")
        );
        assert!(
            rejected(base(vec![def("val", "v", name("undefined"))]))
                .0
                .contains("unresolved name")
        );
        let missing = translate(
            &module(json!(base(vec![]))),
            &Options {
                invariants: vec!["absent".into()],
                ..Options::default()
            },
        )
        .unwrap_err();
        assert!(missing.0.contains("absent"));
        let errors =
            json!({"main": "M", "errors": [{"code": "QNT404"}], "modules": []}).to_string();
        assert!(translate(&errors, &Options::default()).is_err());
    }
}
