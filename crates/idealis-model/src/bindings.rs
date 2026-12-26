//! Bindings generated from a model for its implementations (plan 0102):
//! JSON Schema of the configuration, the state and the commands, a Rust
//! trait with its types, TypeScript types with a driver, a Go interface
//! (plan 0104) and a MoonBit trait (plan 0105) with strict decoders.
//!
//! The JSON form is the contract every language shares:
//!
//! - an atom of a signature is its name with its index (`"User0"`), an enum
//!   member its name (`"JPY"`), a Bool a JSON boolean, an Int a JSON
//!   integer, and a record an object of its fields;
//! - a unary relation is an array of elements (`set`, `some`), an element
//!   or `null` (`lone`), or an element (`one`);
//! - a binary relation is an object with a key for every atom of its
//!   domain, each holding the value a unary relation of the same
//!   multiplicity would;
//! - the configuration and the state are objects of their relations, and a
//!   command is `{"kind": action, param: element, ...}`. An argument named
//!   `kind` uses the key `"$kind"` to preserve the action tag.
mod rust_names;
mod structured;

use std::collections::BTreeSet;

use crate::reference::Data;
use idealis_syntax::{
    Action, Arith, BOOL, Expr, INT, Model, Mult, NAT, Phase, Record, SetOp, Shape,
};

/// `d ranges over -k..k` for each parameter of `action` bounded by a set
/// expression (#321). An implementation receives only those arguments from
/// the model's runs; the types keep the parameter's sort.
fn domain_notes(action: &Action) -> Vec<String> {
    action
        .params
        .iter()
        .filter_map(|(param, _)| {
            let domain = action.domains.get(param)?;
            Some(format!(
                "{param} ranges over {}, read in the state before the step.",
                source_text(domain)
            ))
        })
        .collect()
}

/// A checked set expression in the `.ideal` syntax, for documentation.
fn source_text(expression: &Expr) -> String {
    let operand = |inner: &Expr| match inner {
        Expr::Binary(..) | Expr::Arith(..) | Expr::Range(..) | Expr::If(..) => {
            format!("({})", source_text(inner))
        }
        _ => source_text(inner),
    };
    match expression {
        Expr::Name(name) => name.clone(),
        Expr::None => "none".to_owned(),
        Expr::Literal(value) => value.to_string(),
        Expr::Count(inner) => format!("#{}", operand(inner)),
        Expr::Arith(Arith::Sub, zero, inner) if **zero == Expr::Literal(0) => {
            format!("-{}", operand(inner))
        }
        Expr::Arith(op, left, right) => {
            let op = op.symbol();
            format!("{} {op} {}", operand(left), operand(right))
        }
        // `..` binds more weakly than every operator in its ends.
        Expr::Range(low, high) => format!("{}..{}", source_text(low), source_text(high)),
        Expr::Binary(SetOp::SetUnion, left, right) => {
            format!("union({}, {})", source_text(left), source_text(right))
        }
        Expr::Binary(SetOp::SetDifference, left, right) => {
            format!("difference({}, {})", source_text(left), source_text(right))
        }
        Expr::Binary(SetOp::WithoutKeys, left, right) => {
            format!("withoutKeys({}, {})", source_text(left), source_text(right))
        }
        Expr::Binary(SetOp::Join, left, right) => {
            format!("{}.{}", operand(left), operand(right))
        }
        Expr::Binary(op, left, right) => {
            let op = match op {
                SetOp::Union => "+",
                SetOp::Override => "++",
                SetOp::Difference => "-",
                SetOp::Intersection => "&",
                SetOp::Product => "->",
                _ => "*",
            };
            format!("{} {op} {}", operand(left), operand(right))
        }
        Expr::At(phase, inner) => {
            let phase = match phase {
                Phase::Before => "before",
                Phase::After => "after",
            };
            format!("{phase}({})", source_text(inner))
        }
        Expr::Keys(inner) => format!("keys({})", source_text(inner)),
        Expr::Elements(inner) => format!("elements({})", source_text(inner)),
        _ => "a set expression".to_owned(),
    }
}

/// What a sort is, for the bindings.
enum Kind<'a> {
    Sig,
    Enum(&'a [String]),
    Bool,
    Int,
    Nat,
    /// A range sort (#271): the integers from the first to the last.
    Range(i64, i64),
    Sum(&'a [String]),
    Record(&'a Record),
    Sequence(&'a crate::Sequence),
    Variant(&'a crate::Variant),
}

fn kind<'a>(model: &'a Model, sort: &str) -> Kind<'a> {
    if sort == INT {
        return Kind::Int;
    }
    if sort == NAT {
        return Kind::Nat;
    }
    if sort == BOOL {
        return Kind::Bool;
    }
    if let Some(seq) = model.sequence(sort) {
        return Kind::Sequence(seq);
    }
    if let Some(variant) = model.variant(sort) {
        return Kind::Variant(variant);
    }
    if let Some(record) = model.record(sort) {
        return Kind::Record(record);
    }
    if let Some((_, members)) = model.enums.iter().find(|(name, _)| name == sort) {
        return Kind::Enum(members);
    }
    if let Some((_, children)) = model.sums.iter().find(|(name, _)| name == sort) {
        return Kind::Sum(children);
    }
    if let Some((low, high)) = model.range_bounds(sort) {
        return Kind::Range(low, high);
    }
    Kind::Sig
}

/// The names of a sort's atoms, as JSON keys.
pub fn keys(model: &Model, sort: &str) -> Vec<String> {
    match kind(model, sort) {
        Kind::Sig => model.sig_atom_names(sort),
        Kind::Enum(members) => members.to_vec(),
        // An integer atom is its decimal text, as JSON object keys are.
        Kind::Range(low, high) => (low..=high).map(|value| value.to_string()).collect(),
        Kind::Bool => vec!["false".into(), "true".into()],
        Kind::Sum(children) => children
            .iter()
            .flat_map(|child| keys(model, child))
            .collect(),
        // A record key is the JSON text of the record (#385).
        Kind::Record(_) => key_values(model, sort).iter().map(key).collect(),
        Kind::Int | Kind::Nat | Kind::Sequence(_) | Kind::Variant(_) => {
            unreachable!("the parser admits only atoms and records of them as keys")
        }
    }
}

/// The JSON object key of a value that a relation starts at: an atom's name,
/// an integer's decimal text, or a record as JSON text without spaces, its
/// fields in declaration order (#385).
pub fn key(value: &Data) -> String {
    match value {
        Data::Atom(name) => name.clone(),
        Data::Int(value) => value.to_string(),
        Data::Record(_, fields) => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, value)| {
                    let text = match value {
                        // Bool's atoms are JSON booleans; no other atom has
                        // their names.
                        Data::Atom(atom) if atom != "true" && atom != "false" => quote(atom),
                        value => key(value),
                    };
                    format!("{}:{text}", quote(name))
                })
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Data::Sequence(_) | Data::Variant(..) => {
            unreachable!("the parser admits only atoms and records of them as keys")
        }
    }
}

/// The values of a key record or of one of its fields, in the scope.
pub fn key_values(model: &Model, sort: &str) -> Vec<Data> {
    let (low, high) = model.scope.ints.unwrap_or((0, -1));
    match kind(model, sort) {
        Kind::Int => (low..=high).map(Data::Int).collect(),
        Kind::Nat => (low.max(0)..=high).map(Data::Int).collect(),
        Kind::Range(low, high) => (low..=high).map(Data::Int).collect(),
        Kind::Record(record) => record
            .fields
            .iter()
            .fold(vec![Vec::new()], |rows: Vec<Vec<_>>, (name, sort)| {
                let values = key_values(model, sort);
                rows.iter()
                    .flat_map(|row| {
                        values.iter().map(move |value| {
                            let mut row = row.clone();
                            row.push((name.clone(), value.clone()));
                            row
                        })
                    })
                    .collect()
            })
            .into_iter()
            .map(|fields| Data::Record(record.name.clone(), fields))
            .filter(|value| {
                record
                    .refinements
                    .iter()
                    .all(|clause| clause.holds(|path| integer_field(value, path)))
            })
            .collect(),
        _ => keys(model, sort).into_iter().map(Data::Atom).collect(),
    }
}

fn integer_field(value: &Data, path: &[String]) -> i64 {
    let field = path.iter().fold(value, |value, name| match value {
        Data::Record(_, fields) => &fields.iter().find(|(field, _)| field == name).unwrap().1,
        _ => unreachable!("checked field path"),
    });
    match field {
        Data::Int(value) => *value,
        _ => unreachable!("checked numeric field"),
    }
}

fn quote(text: &str) -> String {
    // Only a record key holds a quotation mark (#385); names never do.
    format!("\"{}\"", text.replace('"', "\\\""))
}

#[derive(Clone, Copy)]
enum RefinementTarget {
    Rust,
    TypeScript,
    Go,
    MoonBit,
}

fn refinement_test(record: &Record, target: RefinementTarget) -> String {
    use crate::RefinementOperand;
    let mut tests = Vec::new();
    for clause in &record.refinements {
        let mut operand = |operand: &RefinementOperand| match operand {
            RefinementOperand::Literal(value) => match target {
                RefinementTarget::Rust => format!("{value}i128"),
                RefinementTarget::Go => format!("int64({value})"),
                _ => value.to_string(),
            },
            RefinementOperand::Field(path) => {
                let fields = path
                    .iter()
                    .map(|field| match target {
                        RefinementTarget::Go => capital(field),
                        RefinementTarget::Rust => rust_ident(field).into_owned(),
                        _ => field.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(".");
                let field = format!("x.{fields}");
                match target {
                    RefinementTarget::Rust => format!("i128::from({field})"),
                    RefinementTarget::Go => format!("int64({field})"),
                    RefinementTarget::TypeScript => {
                        let safe = format!("Number.isSafeInteger({field})");
                        if !tests.contains(&safe) {
                            tests.push(safe);
                        }
                        field
                    }
                    RefinementTarget::MoonBit => field,
                }
            }
        };
        let left = operand(&clause.left);
        let right = operand(&clause.right);
        let op = match (clause.symbol(), target) {
            ("=", RefinementTarget::TypeScript) => "===",
            ("!=", RefinementTarget::TypeScript) => "!==",
            ("=", _) => "==",
            (op, _) => op,
        };
        tests.push(format!("{left} {op} {right}"));
    }
    tests.join(" && ")
}

fn target(shape: &Shape) -> (&str, Mult) {
    match shape {
        Shape::Unary { sig, mult } => (sig, *mult),
        Shape::Binary { to, mult, .. } => (to, *mult),
    }
}

/// The key of an argument in the flat command JSON object.
pub fn command_argument_key(param: &str) -> &str {
    if param == "kind" { "$kind" } else { param }
}

/// The model as the bindings show it: a parameter that a composition
/// renamed (#227) under the name its component writes. Each action's
/// parameters come from one declaration, so their written names differ.
fn presented(model: &Model) -> std::borrow::Cow<'_, Model> {
    if model.written_parameters.is_empty() {
        return std::borrow::Cow::Borrowed(model);
    }
    let mut shown = model.clone();
    for (action, original) in shown.actions.iter_mut().zip(&model.actions) {
        for ((param, _), (lowered, _)) in action.params.iter_mut().zip(&original.params) {
            *param = model.written_parameter(&original.name, lowered).to_owned();
        }
        if let Some(result) = &mut action.result {
            result.name = model
                .written_parameter(&original.name, &result.name)
                .to_owned();
        }
    }
    std::borrow::Cow::Owned(shown)
}

/// The sort and multiplicity of an action's result (#395).
fn returned(action: &Action) -> Option<(&str, Mult)> {
    action.result.as_ref().map(|result| target(&result.shape))
}

/// Whether a behavior of the model has a result: only then do the bindings
/// mention results, so that the others stay as they were.
fn has_results(model: &Model) -> bool {
    model.actions.iter().any(|action| action.result.is_some())
}

/// The `$defs` key of a sort's definition in the JSON Schema (#345). The
/// schema's own definitions keep the keys `Config`, `State` and `Command`,
/// so a sort of one of those names is defined as `__idealis_{name}`, and so
/// is a sort whose name has that prefix, so that no two sorts share a key.
/// The values keep the model's names. `Results` is a definition of its own
/// only in a model with results (#395).
fn schema_key(sort: &str, results: bool) -> std::borrow::Cow<'_, str> {
    if matches!(sort, "Config" | "State" | "Command")
        || results && sort == "Results"
        || sort.starts_with("__idealis_")
    {
        return format!("__idealis_{sort}").into();
    }
    sort.into()
}

/// JSON Schema (draft 2020-12) of `Config`, `State` and `Command`, and of
/// `Results`, the result of each behavior that has one by its name (#395).
pub fn json_schema(model: &Model) -> String {
    let model = &*presented(model);
    let results = has_results(model);
    let element = |sort: &str| format!("{{\"$ref\":\"#/$defs/{}\"}}", schema_key(sort, results));
    let held = |sort: &str, mult: Mult| match mult {
        Mult::Set => format!(
            "{{\"type\":\"array\",\"items\":{},\"uniqueItems\":true}}",
            element(sort)
        ),
        Mult::Some => format!(
            "{{\"type\":\"array\",\"items\":{},\"uniqueItems\":true,\"minItems\":1}}",
            element(sort)
        ),
        Mult::Lone => format!("{{\"anyOf\":[{},{{\"type\":\"null\"}}]}}", element(sort)),
        Mult::One => element(sort),
    };
    let object = |properties: Vec<(String, String)>| {
        let names: Vec<String> = properties.iter().map(|(name, _)| quote(name)).collect();
        let fields: Vec<String> = properties
            .iter()
            .map(|(name, schema)| format!("{}:{schema}", quote(name)))
            .collect();
        format!(
            "{{\"type\":\"object\",\"properties\":{{{}}},\"required\":[{}],\"additionalProperties\":false}}",
            fields.join(","),
            names.join(",")
        )
    };
    let relation = |shape: &Shape| match shape {
        Shape::Unary { sig, mult } => held(sig, *mult),
        Shape::Binary { from, to, mult } => object(
            keys(model, from)
                .into_iter()
                .map(|key| (key, held(to, *mult)))
                .collect(),
        ),
    };
    let mut defs: Vec<(String, String)> = Vec::new();
    let mut sorts: Vec<&str> = model.sigs.iter().map(String::as_str).collect();
    sorts.extend(model.enums.iter().map(|(name, _)| name.as_str()));
    sorts.extend(model.sums.iter().map(|(name, _)| name.as_str()));
    sorts.extend(model.ranges.iter().map(|range| range.name.as_str()));
    sorts.extend(model.records.iter().map(|record| record.name.as_str()));
    sorts.extend(model.sequences.iter().map(|seq| seq.name.as_str()));
    sorts.extend(model.variants.iter().map(|v| v.name.as_str()));
    if model.scope.ints.is_some() {
        sorts.push(INT);
    }
    if model.uses_nat() {
        sorts.push(NAT);
    }
    for sort in sorts {
        let schema = match kind(model, sort) {
            Kind::Int => "{\"type\":\"integer\"}".to_owned(),
            Kind::Range(low, high) => {
                format!("{{\"type\":\"integer\",\"minimum\":{low},\"maximum\":{high}}}")
            }
            Kind::Nat => {
                r#"{"type":"integer","minimum":0,"maximum":9223372036854775807}"#.to_owned()
            }
            Kind::Bool => "{\"type\":\"boolean\"}".to_owned(),
            Kind::Sig | Kind::Enum(_) => {
                let names: Vec<String> = keys(model, sort).iter().map(|key| quote(key)).collect();
                format!("{{\"enum\":[{}]}}", names.join(","))
            }
            Kind::Sum(children) => {
                let options: Vec<String> = children.iter().map(|child| element(child)).collect();
                format!("{{\"anyOf\":[{}]}}", options.join(","))
            }
            Kind::Sequence(seq) => object(vec![(
                "$sequence".into(),
                format!(
                    "{{\"type\":\"array\",\"items\":{},\"maxItems\":{}}}",
                    element(&seq.element),
                    seq.max
                ),
            )]),
            Kind::Variant(v) => {
                let cases = v
                    .cases
                    .iter()
                    .map(|case| {
                        let mut fields =
                            vec![("tag".into(), format!("{{\"const\":{}}}", quote(&case.tag)))];
                        if let Some(sort) = &case.payload {
                            fields.push(("value".into(), element(sort)));
                        }
                        object(fields)
                    })
                    .collect::<Vec<_>>()
                    .join(",");
                format!("{{\"oneOf\":[{cases}]}}")
            }
            Kind::Record(record) => object(
                record
                    .fields
                    .iter()
                    .map(|(field, sort)| (field.clone(), element(sort)))
                    .collect(),
            ),
        };
        defs.push((schema_key(sort, results).into_owned(), schema));
    }
    let part = |var: bool| {
        object(
            model
                .relations
                .iter()
                .filter(|relation| relation.var == var)
                .map(|r| (r.name.clone(), relation(&r.shape)))
                .collect(),
        )
    };
    defs.push(("Config".into(), part(false)));
    defs.push(("State".into(), part(true)));
    let commands: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let mut properties = vec![(
                "kind".to_owned(),
                format!("{{\"const\":{}}}", quote(&action.name)),
            )];
            properties.extend(
                action
                    .params
                    .iter()
                    .map(|(param, sort)| (command_argument_key(param).to_owned(), element(sort))),
            );
            object(properties)
        })
        .collect();
    defs.push((
        "Command".into(),
        if commands.is_empty() {
            "false".to_owned()
        } else {
            format!("{{\"oneOf\":[{}]}}", commands.join(","))
        },
    ));
    if results {
        let results = model.actions.iter().filter_map(|action| {
            let (sort, mult) = returned(action)?;
            Some((action.name.clone(), held(sort, mult)))
        });
        defs.push(("Results".into(), object(results.collect())));
    }
    let defs: Vec<String> = defs
        .iter()
        .map(|(name, schema)| format!("{}:{schema}", quote(name)))
        .collect();
    format!(
        "{{\"$schema\":\"https://json-schema.org/draft/2020-12/schema\",\"title\":{},\"$defs\":{{{}}}}}",
        quote(&model.name),
        defs.join(",")
    )
}

fn indent(text: &str, width: usize) -> String {
    text.lines()
        .map(|line| format!("{}{line}", " ".repeat(width)))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The Rust type of an element of a sort.
fn rust_ident(name: &str) -> std::borrow::Cow<'_, str> {
    if matches!(name, "_" | "self" | "Self" | "crate" | "super") || name.starts_with("__idealis_") {
        return format!("__idealis_{name}").into();
    }
    match name {
        "as" | "break" | "const" | "continue" | "else" | "enum" | "extern" | "false" | "fn"
        | "for" | "if" | "impl" | "in" | "let" | "loop" | "match" | "mod" | "move" | "mut"
        | "pub" | "ref" | "return" | "static" | "struct" | "trait" | "true" | "type" | "unsafe"
        | "use" | "where" | "while" | "async" | "await" | "dyn" | "abstract" | "become" | "box"
        | "do" | "final" | "gen" | "macro" | "override" | "priv" | "try" | "typeof" | "unsized"
        | "virtual" | "yield" => format!("r#{name}").into(),
        _ => name.into(),
    }
}

/// How the Rust bindings spell the sorts the model declares (#342).
#[derive(Clone, Copy)]
enum SortNames<'a> {
    /// Every sort renamed, so that the module's tokens show the names the
    /// module itself uses.
    Probe,
    /// The sorts that would collide with those names, renamed.
    Renamed(&'a BTreeSet<String>),
}

/// The Rust type of a sort the model declares: `rust_ident`, or
/// `__idealis_{name}` for a sort renamed because its type would collide
/// with a name the module defines, imports or uses (#342). The atoms keep
/// their names in JSON.
fn rust_sort<'a>(name: &'a str, names: SortNames<'_>) -> std::borrow::Cow<'a, str> {
    let renamed = match names {
        SortNames::Probe => true,
        SortNames::Renamed(renamed) => renamed.contains(name),
    };
    if renamed {
        return format!("__idealis_{name}").into();
    }
    rust_ident(name)
}

/// The sorts whose types would collide with a name of the module (#342).
/// A sig's type is a tuple struct, which is also a value: it collides with
/// any name the module uses, a local variable included. The types of the
/// other sorts collide with the names in the type namespace. A sort named
/// `Result` keeps its name, since the module names `std::result::Result`
/// instead, as it did before; only in a model named `Result`, whose trait
/// the module defines under that name, is it renamed.
fn colliding_sorts(model: &Model, names: &rust_names::Names) -> BTreeSet<String> {
    let result_trait = rust_ident(&model.name) == "Result";
    declared_sorts(model)
        .filter(|name| {
            let ident = rust_ident(name);
            let sig = model.sigs.contains(name);
            (*name != "Result" || result_trait)
                && names.used.contains(&*ident)
                && (sig || names.is_type(&ident))
        })
        .cloned()
        .collect()
}

/// The sorts the model declares that the Rust bindings give a type.
fn declared_sorts(model: &Model) -> impl Iterator<Item = &String> {
    let enums = model.enums.iter().map(|(name, _)| name);
    model
        .sigs
        .iter()
        .chain(enums.filter(|name| *name != BOOL))
        .chain(model.sums.iter().map(|(name, _)| name))
        .chain(model.records.iter().map(|record| &record.name))
        .chain(model.sequences.iter().map(|sequence| &sequence.name))
        .chain(model.variants.iter().map(|variant| &variant.name))
}

/// `definitions` with every `Result<` the module names as
/// `std::result::Result<`, for a model with a sort named `Result`. Comments
/// keep their text.
fn qualify_result(definitions: &str) -> String {
    let mut out = String::with_capacity(definitions.len());
    for line in definitions.split_inclusive('\n') {
        if line.trim_start().starts_with("//") {
            out.push_str(line);
            continue;
        }
        let mut rest = line;
        while let Some(at) = rest.find("Result<") {
            let before = rest[..at].chars().next_back();
            out.push_str(&rest[..at]);
            if !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == ':') {
                out.push_str("std::result::");
            }
            out.push_str("Result<");
            rest = &rest[at + "Result<".len()..];
        }
        out.push_str(rest);
    }
    out
}

fn rust_type(sort: &str, names: SortNames<'_>) -> String {
    match sort {
        INT => "i64".into(),
        NAT => "u64".into(),
        BOOL => "bool".into(),
        other => rust_sort(other, names).into_owned(),
    }
}

fn rust_held(sort: &str, mult: Mult, names: SortNames<'_>) -> String {
    let element = rust_type(sort, names);
    match mult {
        Mult::Set | Mult::Some => format!("BTreeSet<{element}>"),
        Mult::Lone => format!("Option<{element}>"),
        Mult::One => element,
    }
}

fn rust_relation(shape: &Shape, names: SortNames<'_>) -> String {
    match shape {
        Shape::Unary { sig, mult } => rust_held(sig, *mult, names),
        // `lone`: a missing key holds no value.
        Shape::Binary { from, to, mult } => {
            let value = match mult {
                Mult::Lone | Mult::One => rust_type(to, names),
                Mult::Set | Mult::Some => format!("BTreeSet<{}>", rust_type(to, names)),
            };
            format!("BTreeMap<{}, {value}>", rust_type(from, names))
        }
    }
}

/// A Rust module: the sorts as types, `Config`, `State`, `Command`, the
/// model's trait with one method per action, JSON conversions, and a
/// conformance check against the reference semantics through idealis-check.
/// `source` is the model's text, embedded for the conformance check.
pub fn rust(model: &Model, source: &str) -> String {
    rust_module(model, Some(source), None, &[])
}

/// Rust bindings for one check configuration of a model (plan 0166). The
/// embedded source keeps every config; the generated `conformance()` lowers
/// it to `config`, as `model` was lowered, and `conformance_in` checks
/// `config` alone. [`rust_configs`] also lists the other configs that the
/// same types serve.
pub fn rust_configured(model: &Model, source: &str, config: &str) -> String {
    rust_module(model, Some(source), Some(config), &[config])
}

/// Rust bindings for a model with configs (#315), from the model before
/// any config is applied. A config's scope decides the atoms of its sigs,
/// so the types differ between configs that size a sig differently. The
/// bindings serve every config whose types are those of `default`, and
/// `CONFIGS` lists them for `conformance_in`; `conformance()` checks
/// `default`. Without `default`, every config must have the same types, and
/// there is no `conformance()`. A model without configs gives [`rust`].
pub fn rust_configs(model: &Model, source: &str, default: Option<&str>) -> Result<String, String> {
    let names: Vec<&str> = model.config_names().collect();
    if names.is_empty() {
        return match default {
            None => Ok(rust(model, source)),
            Some(name) => Err(format!(
                "no config {name}; model {} has no configs",
                model.name
            )),
        };
    }
    let configured: Vec<(&str, Model)> = names
        .iter()
        .map(|name| (*name, model.configured(name).expect("a declared config")))
        .collect();
    let types = |model: &Model| rust_module(model, None, None, &[]);
    let base = match default {
        Some(name) => configured
            .iter()
            .find(|(config, _)| *config == name)
            .ok_or_else(|| {
                format!(
                    "no config {name}; model {} has configs {}",
                    model.name,
                    names.join(", ")
                )
            })?,
        None => &configured[0],
    };
    let shape = types(&base.1);
    let (serving, other): (Vec<_>, Vec<_>) = configured
        .iter()
        .partition(|(_, configured)| types(configured) == shape);
    if default.is_none() && !other.is_empty() {
        let other: Vec<&str> = other.iter().map(|(config, _)| *config).collect();
        return Err(format!(
            "model {} has configs {}; the types of {} differ from those of {}; choose one with --config NAME",
            model.name,
            names.join(", "),
            other.join(", "),
            base.0
        ));
    }
    let serving: Vec<&str> = serving.iter().map(|(config, _)| *config).collect();
    Ok(rust_module(&base.1, Some(source), default, &serving))
}

/// Rust API bindings for the supplied action surface, without a full-model driver.
pub fn rust_api(model: &Model) -> String {
    rust_module(model, None, None, &[])
}

/// `configs` names the configs the bindings serve, `config` the one
/// `conformance()` checks; a model without configs has neither.
fn rust_module(
    model: &Model,
    source: Option<&str>,
    config: Option<&str>,
    configs: &[&str],
) -> String {
    let model = &*presented(model);
    // The names the module uses depend on what it emits (#342): `MODEL`
    // and the driver come with the source, `CONFIGS` with configs, `Vec`
    // with sums and sequences, and each codec has its locals.
    let probe = rust_items(model, source, config, configs, SortNames::Probe);
    let renamed = colliding_sorts(model, &rust_names::names(&probe));
    rust_items(model, source, config, configs, SortNames::Renamed(&renamed))
}

fn rust_items(
    model: &Model,
    source: Option<&str>,
    config: Option<&str>,
    configs: &[&str],
    names: SortNames<'_>,
) -> String {
    let mut out = format!(
        "//! Generated by idealis-model from the model {} (plan 0102). Do not edit.\n\
         #![allow(dead_code, unused_imports, unused_mut, unused_variables, non_snake_case, non_camel_case_types, clippy::all)]\n\
         use serde_json::{{Map, Value}};\n\
         use std::collections::{{BTreeMap, BTreeSet}};\n\n",
        model.name
    );
    if let Some(source) = source.map(str::trim_end) {
        let literal = if source.contains("\"####") {
            format!("{source:?}")
        } else {
            format!("r####\"{source}\"####")
        };
        out.push_str(&format!("pub const MODEL: &str = {literal};\n\n"));
    }
    let definitions_start = out.len();
    let derive = "#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]";
    out.push_str(
        "fn to_Int(x: &i64) -> Value {\n    Value::from(*x)\n}\n\
         fn from_Int(v: &Value) -> Result<i64, String> {\n    v.as_i64().ok_or_else(|| format!(\"not an integer: {v}\"))\n}\n\
         fn to_Bool(x: &bool) -> Value {\n    Value::Bool(*x)\n}\n\
         fn from_Bool(v: &Value) -> Result<bool, String> {\n    v.as_bool().ok_or_else(|| format!(\"not a boolean: {v}\"))\n}\n\
         fn key_Bool(k: &str) -> Result<bool, String> {\n    match k {\n        \"true\" => Ok(true),\n        \"false\" => Ok(false),\n        _ => Err(format!(\"not a Bool key: {k}\")),\n    }\n}\n\n",
    );
    if model.uses_nat() {
        out.push_str(
            "fn to_Nat(x: &u64) -> Value { Value::from(*x) }\n\
             fn from_Nat(v: &Value) -> Result<u64, String> {\n    v.as_i64().and_then(|x| u64::try_from(x).ok()).ok_or_else(|| format!(\"not a Nat: {v}\"))\n}\n\n",
        );
    }
    for sig in &model.sigs {
        if let Some(definition) = entity_documentation(model, sig) {
            for line in definition.split('\n') {
                out.push_str(&format!("/// {line}\n"));
            }
        }
        let size = model.scope.sizes[sig];
        let ident = rust_sort(sig, names);
        let all: Vec<String> = (0..size).map(|index| format!("{ident}({index})")).collect();
        // A sig with named members names its atoms from a table (#276);
        // the others keep the positional codec.
        if model.sig_members.contains_key(sig) {
            let names: Vec<String> = model.sig_atom_names(sig).iter().map(|n| quote(n)).collect();
            out.push_str(&format!(
                "{derive}\npub struct {ident}(pub u8);\n\
                 impl {ident} {{\n    pub const ALL: [{ident}; {size}] = [{}];\n    pub const NAMES: [&str; {size}] = [{}];\n}}\n\
                 fn to_{sig}(x: &{ident}) -> Value {{\n    Value::String({ident}::NAMES[x.0 as usize].to_owned())\n}}\n\
                 fn from_{sig}(v: &Value) -> Result<{ident}, String> {{\n    let s = v.as_str().ok_or_else(|| format!(\"{sig}: not a string: {{v}}\"))?;\n    key_{sig}(s)\n}}\n\
                 fn key_{sig}(s: &str) -> Result<{ident}, String> {{\n    {ident}::NAMES\n        .iter()\n        .position(|name| *name == s)\n        .map(|n| {ident}(n as u8))\n        .ok_or_else(|| format!(\"not a {sig}: {{s}}\"))\n}}\n\n",
                all.join(", "),
                names.join(", ")
            ));
            continue;
        }
        out.push_str(&format!(
            "{derive}\npub struct {ident}(pub u8);\n\
             impl {ident} {{\n    pub const ALL: [{ident}; {size}] = [{}];\n}}\n\
             fn to_{sig}(x: &{ident}) -> Value {{\n    Value::String(format!(\"{sig}{{}}\", x.0))\n}}\n\
             fn from_{sig}(v: &Value) -> Result<{ident}, String> {{\n    let s = v.as_str().ok_or_else(|| format!(\"{sig}: not a string: {{v}}\"))?;\n    key_{sig}(s)\n}}\n\
             fn key_{sig}(s: &str) -> Result<{ident}, String> {{\n    s.strip_prefix(\"{sig}\")\n        .and_then(|n| n.parse::<u8>().ok())\n        .filter(|n| (*n as usize) < {size})\n        .map({ident})\n        .ok_or_else(|| format!(\"not a {sig}: {{s}}\"))\n}}\n\n",
            all.join(", ")
        ));
    }
    for (name, members) in &model.enums {
        if name == BOOL {
            continue;
        }
        let ident = rust_sort(name, names);
        let variants: Vec<String> = members
            .iter()
            .map(|m| format!("{ident}::{}", rust_ident(m)))
            .collect();
        let to: Vec<String> = members
            .iter()
            .map(|m| format!("        {ident}::{} => \"{m}\",", rust_ident(m)))
            .collect();
        let from: Vec<String> = members
            .iter()
            .map(|m| format!("        \"{m}\" => Ok({ident}::{}),", rust_ident(m)))
            .collect();
        out.push_str(&format!(
            "{derive}\npub enum {ident} {{\n    {}\n}}\n\
             impl {ident} {{\n    pub const ALL: [{ident}; {}] = [{}];\n}}\n\
             fn to_{name}(x: &{ident}) -> Value {{\n    Value::String(\n        match x {{\n{}\n        }}\n        .into(),\n    )\n}}\n\
             fn from_{name}(v: &Value) -> Result<{ident}, String> {{\n    let s = v.as_str().ok_or_else(|| format!(\"{name}: not a string: {{v}}\"))?;\n    key_{name}(s)\n}}\n\
             fn key_{name}(s: &str) -> Result<{ident}, String> {{\n    match s {{\n{}\n        _ => Err(format!(\"not a {name}: {{s}}\")),\n    }}\n}}\n\n",
            members.iter().map(|name| rust_ident(name)).collect::<Vec<_>>().join(",\n    "),
            members.len(),
            variants.join(", "),
            to.join("\n"),
            from.join("\n")
        ));
    }
    for (name, children) in &model.sums {
        let ident = rust_sort(name, names);
        let variants: Vec<String> = children
            .iter()
            .map(|c| {
                let child = rust_sort(c, names);
                format!("{child}({child})")
            })
            .collect();
        let to: Vec<String> = children
            .iter()
            .map(|c| format!("        {ident}::{}(x) => to_{c}(x),", rust_sort(c, names)))
            .collect();
        let from: Vec<String> = children
            .iter()
            .map(|c| {
                format!(
                    "    if let Ok(x) = key_{c}(s) {{\n        return Ok({ident}::{}(x));\n    }}",
                    rust_sort(c, names)
                )
            })
            .collect();
        let all: Vec<String> = children
            .iter()
            .map(|c| {
                let child = rust_sort(c, names);
                format!("{child}::ALL.iter().map(|x| {ident}::{child}(*x))")
            })
            .collect();
        out.push_str(&format!(
            "{derive}\npub enum {ident} {{\n    {}\n}}\n\
             impl {ident} {{\n    pub fn all() -> Vec<{ident}> {{\n        std::iter::empty(){}.collect()\n    }}\n}}\n\
             fn to_{name}(x: &{ident}) -> Value {{\n    match x {{\n{}\n    }}\n}}\n\
             fn from_{name}(v: &Value) -> Result<{ident}, String> {{\n    let s = v.as_str().ok_or_else(|| format!(\"{name}: not a string: {{v}}\"))?;\n    key_{name}(s)\n}}\n\
             fn key_{name}(s: &str) -> Result<{ident}, String> {{\n{}\n    Err(format!(\"not a {name}: {{s}}\"))\n}}\n\n",
            variants.join(",\n    "),
            all.iter().map(|a| format!(".chain({a})")).collect::<String>(),
            to.join("\n"),
            from.join("\n")
        ));
    }
    structured::rust(model, &mut out, names);
    for record in &model.records {
        let ident = rust_sort(&record.name, names);
        let derive = if model.has_structures() {
            "#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]"
        } else {
            derive
        };
        let fields: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| {
                format!("    pub {}: {},", rust_ident(field), rust_type(sort, names))
            })
            .collect();
        let to: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| {
                format!(
                    "    m.insert(\"{field}\".into(), to_{sort}(&x.{}));",
                    rust_ident(field)
                )
            })
            .collect();
        let from: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| {
                format!(
                    "        {}: from_{sort}(o.get(\"{field}\").ok_or(\"{}: missing {field}\")?)?,",
                    rust_ident(field),
                    record.name
                )
            })
            .collect();
        let refinement = refinement_test(record, RefinementTarget::Rust);
        let validate = if refinement.is_empty() {
            String::new()
        } else {
            format!(
                "    if !({refinement}) {{\n        return Err(\"{}: violates where constraint\".into());\n    }}\n",
                record.name
            )
        };
        let constructor = if record.refinements.is_empty() {
            format!("    Ok({ident} {{\n{}\n    }})", from.join("\n"))
        } else {
            format!(
                "    let x = {ident} {{\n{}\n    }};\n{validate}    Ok(x)",
                from.join("\n")
            )
        };
        if !record.refinements.is_empty() {
            let name = &record.name;
            out.push_str(&format!("pub fn decode_{name}(value: &Value) -> Result<{ident}, String> {{ from_{name}(value) }}\n"));
        }
        out.push_str(&format!(
            "{derive}\npub struct {ident} {{\n{}\n}}\n\
             fn to_{name}(x: &{ident}) -> Value {{\n    let mut m = Map::new();\n{}\n    Value::Object(m)\n}}\n\
             fn from_{name}(v: &Value) -> Result<{ident}, String> {{\n    let o = v.as_object().ok_or_else(|| format!(\"{name}: not an object: {{v}}\"))?;\n    if o.len() != {} {{\n        return Err(format!(\"{name}: unexpected fields: {{v}}\"));\n    }}\n{constructor}\n}}\n\n",
            fields.join("\n"),
            to.join("\n"),
            record.fields.len(),
            name = record.name
        ));
    }
    // Every atom of a sort, for the keys of binary relations.
    let all = |sort: &str| -> String {
        match kind(model, sort) {
            Kind::Bool => "[false, true].to_vec()".into(),
            Kind::Sum(_) => format!("{}::all()", rust_sort(sort, names)),
            _ => format!("{}::ALL.to_vec()", rust_sort(sort, names)),
        }
    };
    let key_fn = |sort: &str| format!("key_{sort}");
    for var in [false, true] {
        let name = if var { "State" } else { "Config" };
        let relations: Vec<_> = model.relations.iter().filter(|r| r.var == var).collect();
        let fields: Vec<String> = relations
            .iter()
            .map(|r| {
                format!(
                    "    pub {}: {},",
                    rust_ident(&r.name),
                    rust_relation(&r.shape, names)
                )
            })
            .collect();
        let mut to = Vec::new();
        let mut from = Vec::new();
        for relation in &relations {
            let field = &relation.name;
            let ident = rust_ident(field);
            let (sort, mult) = target(&relation.shape);
            let held_to = |value: &str| match mult {
                Mult::Set | Mult::Some => {
                    format!("Value::Array({value}.iter().map(to_{sort}).collect())")
                }
                Mult::Lone => format!("{value}.as_ref().map_or(Value::Null, to_{sort})"),
                Mult::One => format!("to_{sort}(&{value})"),
            };
            let held_from = |value: &str| match mult {
                Mult::Set | Mult::Some => format!(
                    "{value}.as_array().ok_or(\"{field}: not an array\")?.iter().map(from_{sort}).collect::<Result<BTreeSet<_>, _>>()?"
                ),
                Mult::Lone => format!(
                    "if {value}.is_null() {{ None }} else {{ Some(from_{sort}({value})?) }}"
                ),
                Mult::One => format!("from_{sort}({value})?"),
            };
            match &relation.shape {
                Shape::Unary { .. } => {
                    to.push(format!(
                        "    m.insert(\"{field}\".into(), {});",
                        held_to(&format!("self.{ident}"))
                    ));
                    from.push(format!(
                        "        {ident}: {{\n            let v = o.get(\"{field}\").ok_or(\"missing {field}\")?;\n            {}\n        }},",
                        held_from("v")
                    ));
                }
                Shape::Binary { from: domain, .. } => {
                    let empty = match mult {
                        Mult::Set | Mult::Some => "Value::Array(Vec::new())".to_owned(),
                        _ => "Value::Null".to_owned(),
                    };
                    let present = match mult {
                        Mult::Set | Mult::Some => "Value::Array(x.iter().map(to_TARGET).collect())"
                            .replace("TARGET", sort),
                        _ => format!("to_{sort}(x)"),
                    };
                    to.push(format!(
                        "    {{\n        let mut r = Map::new();\n        for k in {} {{\n            let key = match to_{domain}(&k) {{\n                Value::String(s) => s,\n                other => other.to_string(),\n            }};\n            r.insert(key, self.{ident}.get(&k).map_or({empty}, |x| {present}));\n        }}\n        m.insert(\"{field}\".into(), Value::Object(r));\n    }}",
                        all(domain)
                    ));
                    let insert = match mult {
                        Mult::Set | Mult::Some => format!(
                            "r.insert(k, v.as_array().ok_or(\"{field}: not an array\")?.iter().map(from_{sort}).collect::<Result<BTreeSet<_>, _>>()?);"
                        ),
                        Mult::Lone => format!(
                            "if !v.is_null() {{\n                    r.insert(k, from_{sort}(v)?);\n                }}"
                        ),
                        Mult::One => format!("r.insert(k, from_{sort}(v)?);"),
                    };
                    from.push(format!(
                        "        {ident}: {{\n            let mut r = BTreeMap::new();\n            let o = o.get(\"{field}\").and_then(Value::as_object).ok_or(\"{field}: not an object\")?;\n            for (key, v) in o {{\n                let k = {}(key)?;\n                {insert}\n            }}\n            r\n        }},",
                        key_fn(domain)
                    ));
                }
            }
        }
        out.push_str(&format!(
            "#[derive(Clone, Debug, PartialEq, Eq)]\npub struct {name} {{\n{}\n}}\n\
             impl {name} {{\n    pub fn to_json(&self) -> Value {{\n        let mut m = Map::new();\n{}\n        Value::Object(m)\n    }}\n\
             pub fn from_json(v: &Value) -> Result<Self, String> {{\n        let o = v.as_object().ok_or(\"{name}: not an object\")?;\n        Ok(Self {{\n{}\n        }})\n    }}\n}}\n\n",
            fields.join("\n"),
            to.iter()
                .map(|block| indent(block, 4))
                .collect::<Vec<_>>()
                .join("\n"),
            from.join("\n")
        ));
    }
    // Commands and the trait.
    let variants: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let params: Vec<String> = action
                .params
                .iter()
                .map(|(param, sort)| format!("{}: {}", rust_ident(param), rust_type(sort, names)))
                .collect();
            format!(
                "    {} {{ {} }},",
                rust_ident(&action.name),
                params.join(", ")
            )
        })
        .collect();
    let from: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let params: Vec<String> = action
                .params
                .iter()
                .map(|(param, sort)| {
                    format!(
                        "{}: from_{sort}(o.get(\"{key}\").ok_or(\"{}: missing {param}\")?)?",
                        rust_ident(param),
                        action.name,
                        key = command_argument_key(param)
                    )
                })
                .collect();
            format!(
                "            \"{}\" => Command::{} {{ {} }},",
                action.name,
                rust_ident(&action.name),
                params.join(", ")
            )
        })
        .collect();
    out.push_str(&format!(
        "#[derive(Clone, Debug, PartialEq, Eq)]\npub enum Command {{\n{}\n}}\n\
         impl Command {{\n    pub fn from_json(v: &Value) -> Result<Self, String> {{\n        let o = v.as_object().ok_or(\"Command: not an object\")?;\n        let kind = o.get(\"kind\").and_then(Value::as_str).ok_or(\"Command: no kind\")?;\n        Ok(match kind {{\n{}\n            other => return Err(format!(\"no action {{other}}\")),\n        }})\n    }}\n}}\n\n",
        variants.join("\n"),
        from.join("\n")
    ));
    let methods: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let params: Vec<String> = action
                .params
                .iter()
                .map(|(param, sort)| format!(", {}: {}", rust_ident(param), rust_type(sort, names)))
                .collect();
            let notes: String = domain_notes(action)
                .iter()
                .map(|note| format!("\n    /// {note}"))
                .collect();
            if let Some(result) = &action.result {
                let (sort, mult) = target(&result.shape);
                return format!(
                    "    /// Applies `{}` when its guards hold and returns `{}`, or `None`.{notes}\n    fn {}(&mut self{}) -> Option<{}>;",
                    action.name,
                    result.name,
                    rust_ident(&action.name),
                    params.concat(),
                    rust_held(sort, mult, names)
                );
            }
            format!(
                "    /// Applies `{}` when its guards hold, and says whether it did.{notes}\n    fn {}(&mut self{}) -> bool;",
                action.name, rust_ident(&action.name),
                params.concat()
            )
        })
        .collect();
    let actions = if source.is_some() {
        "actions; `conformance` checks it against the model."
    } else {
        "public actions."
    };
    out.push_str(&format!(
        "/// The model {0}: an implementation keeps the state and applies the\n\
         /// {actions}\n\
         pub trait {model_ident}: Sized {{\n    fn new(config: &Config) -> Self;\n    fn state(&self) -> State;\n{1}\n}}\n\n",
        model.name,
        methods.join("\n"),
        model_ident = rust_ident(&model.name),
    ));
    if source.is_some() {
        rust_driver(model, config, configs, &mut out);
    }
    // A sort can be named Result. Qualify the generated result types in
    // that case, leaving the embedded source intact.
    if declared_sorts(model).any(|name| name == "Result") {
        let qualified = qualify_result(&out[definitions_start..]);
        out.replace_range(definitions_start.., &qualified);
    }
    out
}

fn rust_driver(model: &Model, config: Option<&str>, configs: &[&str], out: &mut String) {
    let results = has_results(model);
    let calls: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let params: Vec<_> = action
                .params
                .iter()
                .map(|(name, _)| rust_ident(name))
                .collect();
            let answer = match returned(action) {
                _ if !results => String::new(),
                None => ".then_some(None)".to_owned(),
                Some((sort, mult)) => format!(
                    ".map(|x| Some({}))",
                    match mult {
                        Mult::Set | Mult::Some =>
                            format!("Value::Array(x.iter().map(to_{sort}).collect())"),
                        Mult::Lone => format!("x.as_ref().map_or(Value::Null, to_{sort})"),
                        Mult::One => format!("to_{sort}(&x)"),
                    }
                ),
            };
            format!(
                "            Command::{0} {{ {1} }} => domain.{0}({1}){answer},",
                rust_ident(&action.name),
                params.join(", ")
            )
        })
        .collect();
    let apply = if results {
        format!(
            "    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {{\n        let reply = self.answer(command)?;\n        Ok((reply.accepted, reply.state))\n    }}\n    fn answer(&mut self, command: &Value) -> Result<idealis_check::conform::Reply, String> {{\n        let domain = self.0.as_mut().ok_or(\"apply before reset\")?;\n        let answer: Option<Option<Value>> = match Command::from_json(command)? {{\n{}\n        }};\n        Ok(idealis_check::conform::Reply {{\n            accepted: answer.is_some(),\n            state: domain.state().to_json(),\n            result: answer.flatten(),\n        }})\n    }}",
            calls.join("\n")
        )
    } else {
        format!(
            "    fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {{\n        let domain = self.0.as_mut().ok_or(\"apply before reset\")?;\n        let accepted = match Command::from_json(command)? {{\n{}\n        }};\n        Ok((accepted, domain.state().to_json()))\n    }}",
            calls.join("\n")
        )
    };
    out.push_str(&format!(
        "/// Drives an implementation for idealis-check's conformance check.\n\
         pub struct Driver<I>(pub Option<I>);\n\
         impl<I: {0}> idealis_check::conform::Driver for Driver<I> {{\n    fn reset(&mut self, config: &Value) -> Result<Value, String> {{\n        let domain = I::new(&Config::from_json(config)?);\n        let state = domain.state().to_json();\n        self.0 = Some(domain);\n        Ok(state)\n    }}\n{apply}\n}}\n\n\
         ",
        rust_ident(&model.name),
    ));
    let trait_name = rust_ident(&model.name);
    let limits = match model.limits.changed() {
        changed if changed.is_empty() => String::new(),
        changed => format!(
            "    let mut limits = idealis_model::Limits::default();\n    limits.read({changed:?}).expect(\"the limits the model was read with\");\n"
        ),
    };
    let read = if limits.is_empty() {
        "parse(MODEL)"
    } else {
        "parse_within(MODEL, &limits)"
    };
    let parse = format!(
        "{limits}    let model = idealis_model::{read}.expect(\"the generated model parses\");"
    );
    let check = "    idealis_check::conform::conform(&model, &mut Driver::<I>(None), budget)";
    let written = written_parameters(model);
    if configs.is_empty() {
        out.push_str(&format!(
            "/// Checks an implementation against the model's reference semantics.\n\
             pub fn conformance<I: {trait_name}>(budget: idealis_check::conform::Budget) -> idealis_check::conform::Report {{\n{parse}{written}\n{check}\n}}\n",
        ));
        return;
    }
    // A model with configs (#315): one check per config the types serve.
    let listed: Vec<String> = configs.iter().map(|name| format!("{name:?}")).collect();
    out.push_str(&format!(
        "/// The configs of the model these types serve: those whose scope\n\
         /// gives their sigs the same atoms.\n\
         pub const CONFIGS: &[&str] = &[{}];\n\n\
         /// Checks an implementation against one config of `CONFIGS`.\n\
         pub fn conformance_in<I: {trait_name}>(config: &str, budget: idealis_check::conform::Budget) -> idealis_check::conform::Report {{\n    if !CONFIGS.contains(&config) {{\n        return idealis_check::conform::Report::error(format!(\"no config {{config}} in these bindings; they serve {{}}\", CONFIGS.join(\", \")));\n    }}\n{parse}\n    let model = model.configured(config).expect(\"the generated config exists\");{written}\n{check}\n}}\n",
        listed.join(", ")
    ));
    if let Some(name) = config {
        out.push_str(&format!(
            "\n/// Checks an implementation against the config {name}.\n\
             pub fn conformance<I: {trait_name}>(budget: idealis_check::conform::Budget) -> idealis_check::conform::Report {{\n    conformance_in::<I>({name:?}, budget)\n}}\n",
        ));
    }
}

/// Restores the written names of renamed parameters (#227) on the model the
/// conformance check parses from the flattened source, so its commands
/// use the keys of the generated `Command`.
fn written_parameters(model: &Model) -> String {
    let entries: Vec<String> = model
        .written_parameters
        .iter()
        .flat_map(|(declaration, parameters)| {
            parameters.iter().map(move |(lowered, written)| {
                format!("({declaration:?}, {lowered:?}, {written:?})")
            })
        })
        .collect();
    if entries.is_empty() {
        return String::new();
    }
    format!(
        "\n    let mut model = model;\n    for (declaration, lowered, written) in [{}] {{\n        model\n            .written_parameters\n            .entry(declaration.to_owned())\n            .or_default()\n            .insert(lowered.to_owned(), written.to_owned());\n    }}",
        entries.join(", ")
    )
}

/// The TypeScript type of an element of a sort.
fn ts_type(sort: &str) -> String {
    match sort {
        INT => "number".into(),
        BOOL => "boolean".into(),
        other => other.into(),
    }
}

fn ts_relation(shape: &Shape) -> String {
    let held = |sort: &str, mult: Mult| match mult {
        Mult::Set | Mult::Some => format!("ReadonlySet<{}>", ts_type(sort)),
        Mult::Lone => format!("{} | undefined", ts_type(sort)),
        Mult::One => ts_type(sort),
    };
    match shape {
        Shape::Unary { sig, mult } => held(sig, *mult),
        Shape::Binary { from, to, mult } => {
            let value = match mult {
                Mult::Lone | Mult::One => ts_type(to),
                _ => format!("ReadonlySet<{}>", ts_type(to)),
            };
            format!("ReadonlyMap<{}, {value}>", ts_type(from))
        }
    }
}

fn entity_documentation(model: &Model, name: &str) -> Option<String> {
    let default = model.entity_definitions.get(name).map(String::as_str);
    let Some(translations) = model.entity_translations.get(name) else {
        return default.map(str::to_owned);
    };
    let mut sections: Vec<_> = default.into_iter().map(str::to_owned).collect();
    sections.extend(
        translations
            .iter()
            .map(|(tag, text)| format!("[{tag}] {text}")),
    );
    Some(sections.join("\n\n"))
}

/// A TypeScript module: the sorts as types, `Config`, `State`, `Command`,
/// the `Domain` an implementation provides, JSON conversions, and `serve`,
/// which speaks idealis-check's JSON Lines driver protocol on stdin and stdout.
pub fn typescript(model: &Model) -> String {
    typescript_module(model, true)
}

/// TypeScript declarations for the model's values, snapshots, and commands.
pub fn typescript_types(model: &Model) -> String {
    typescript_module(model, false)
}

fn typescript_module(model: &Model, runtime: bool) -> String {
    let model = &*presented(model);
    let mut out = format!(
        "// Generated by idealis-model from the model {} (plan 0102). Do not edit.\n",
        model.name
    );
    if runtime {
        out.push_str("import { createInterface } from \"node:readline\";\n\n");
    }
    let mut converters = String::new();
    for sig in &model.sigs {
        if let Some(definition) = entity_documentation(model, sig) {
            let definition = definition.replace("*/", "*&#47;");
            if definition.contains('\n') {
                out.push_str("/**\n");
                for line in definition.split('\n') {
                    out.push_str(&format!(" * {line}\n"));
                }
                out.push_str(" */\n");
            } else {
                out.push_str(&format!("/** {definition} */\n"));
            }
        }
        out.push_str(&format!(
            "export type {sig} = string & {{ readonly __sort: \"{sig}\" }};\n"
        ));
        if !runtime {
            continue;
        }
        let names: Vec<String> = keys(model, sig).iter().map(|k| quote(k)).collect();
        out.push_str(&format!(
            "export const {sig}s: readonly {sig}[] = [{}] as readonly string[] as readonly {sig}[];\n",
            names.join(", ")
        ));
        converters.push_str(&format!(
            "function from_{sig}(v: unknown): {sig} {{\n  if (typeof v !== \"string\" || !({sig}s as readonly string[]).includes(v)) throw new Error(`not a {sig}: ${{JSON.stringify(v)}}`);\n  return v as {sig};\n}}\nconst to_{sig} = (x: {sig}): unknown => x;\n"
        ));
    }
    for (name, members) in &model.enums {
        if name == BOOL {
            continue;
        }
        let names: Vec<String> = members.iter().map(|m| quote(m)).collect();
        out.push_str(&format!("export type {name} = {};\n", names.join(" | ")));
        if !runtime {
            continue;
        }
        out.push_str(&format!(
            "export const {name}s: readonly {name}[] = [{}];\n",
            names.join(", ")
        ));
        converters.push_str(&format!(
            "function from_{name}(v: unknown): {name} {{\n  if (!({name}s as readonly unknown[]).includes(v)) throw new Error(`not a {name}: ${{JSON.stringify(v)}}`);\n  return v as {name};\n}}\nconst to_{name} = (x: {name}): unknown => x;\n"
        ));
    }
    converters.push_str(
        "function from_Bool(v: unknown): boolean {\n  if (typeof v !== \"boolean\") throw new Error(`not a boolean: ${JSON.stringify(v)}`);\n  return v;\n}\nconst to_Bool = (x: boolean): unknown => x;\nconst key_Bool = (k: string): boolean => {\n  if (k !== \"true\" && k !== \"false\") throw new Error(`not a Bool key: ${k}`);\n  return k === \"true\";\n};\n\
         function from_Int(v: unknown): number {\n  if (typeof v !== \"number\" || !Number.isInteger(v)) throw new Error(`not an integer: ${JSON.stringify(v)}`);\n  return v;\n}\nconst to_Int = (x: number): unknown => x;\n",
    );
    if model.uses_nat() {
        out.push_str("export type Nat = number & { readonly __sort: \"Nat\" };\n");
        converters.push_str(
            "export function decodeNat(value: unknown): Nat {\n  if (typeof value !== \"number\" || !Number.isSafeInteger(value) || value < 0) throw new Error(`not a Nat: ${JSON.stringify(value)}`);\n  return value as Nat;\n}\nconst from_Nat = decodeNat;\nconst to_Nat = (value: Nat): unknown => value;\n",
        );
    }
    for (name, children) in &model.sums {
        out.push_str(&format!("export type {name} = {};\n", children.join(" | ")));
        if !runtime {
            continue;
        }
        out.push_str(&format!(
            "export const {name}s: readonly {name}[] = [{}];\n",
            children
                .iter()
                .map(|c| format!("...{c}s"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
        converters.push_str(&format!(
            "function from_{name}(v: unknown): {name} {{\n  if (!({name}s as readonly unknown[]).includes(v)) throw new Error(`not a {name}: ${{JSON.stringify(v)}}`);\n  return v as {name};\n}}\nconst to_{name} = (x: {name}): unknown => x;\n"
        ));
    }
    structured::typescript(model, &mut out, &mut converters);
    if model.records.iter().any(|record| record.data.is_some()) {
        out.push_str("declare const $data: unique symbol;\n");
    }
    for record in &model.records {
        let mut fields: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| format!("readonly {field}: {}", ts_type(sort)))
            .collect();
        let cast = if record.data.is_some() {
            let name = &record.name;
            fields.push(format!("readonly [$data]: \"{name}\""));
            if runtime {
                out.push_str(&format!("export {{ from_{name} as decode{name} }};\n"));
            }
            format!(" as {name}")
        } else {
            String::new()
        };
        out.push_str(&format!(
            "export interface {} {{ {} }}\n",
            record.name,
            fields.join("; ")
        ));
        if !runtime {
            continue;
        }
        let from: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| format!("{field}: from_{sort}(o.{field})"))
            .collect();
        let to: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| format!("{field}: to_{sort}(x.{field})"))
            .collect();
        let refinement = refinement_test(record, RefinementTarget::TypeScript);
        let value = from.join(", ");
        let constructor = if refinement.is_empty() {
            format!("  return {{ {value} }}{cast};")
        } else {
            format!(
                "  const x = {{ {value} }};\n  if (!({refinement})) throw new Error(\"{}: violates where constraint\");\n  return x{cast};",
                record.name
            )
        };
        converters.push_str(&format!(
            "function from_{0}(v: unknown): {0} {{\n  if (typeof v !== \"object\" || v === null || Object.keys(v).length !== {1}) throw new Error(`not a {0}: ${{JSON.stringify(v)}}`);\n  const o = v as Record<string, unknown>;\n{constructor}\n}}\nconst to_{0} = (x: {0}): unknown => ({{ {2} }});\n",
            record.name,
            record.fields.len(),
            to.join(", ")
        ));
    }
    let key = |sort: &str| -> String {
        match kind(model, sort) {
            Kind::Bool => "key_Bool".into(),
            _ => format!("from_{sort}"),
        }
    };
    let all = |sort: &str| -> String {
        match kind(model, sort) {
            Kind::Bool => "[false, true]".into(),
            _ => format!("{sort}s"),
        }
    };
    for var in [false, true] {
        let name = if var { "State" } else { "Config" };
        let relations: Vec<_> = model.relations.iter().filter(|r| r.var == var).collect();
        let fields: Vec<String> = relations
            .iter()
            .map(|r| format!("  readonly {}: {};", r.name, ts_relation(&r.shape)))
            .collect();
        out.push_str(&format!(
            "export interface {name} {{\n{}\n}}\n",
            fields.join("\n")
        ));
        if !runtime {
            continue;
        }
        let mut from = Vec::new();
        let mut to = Vec::new();
        for relation in &relations {
            let field = &relation.name;
            let (sort, mult) = target(&relation.shape);
            let held_from = |value: &str| match mult {
                Mult::Set | Mult::Some => {
                    format!("new Set((({value}) as unknown[]).map(from_{sort}))")
                }
                Mult::Lone => format!("({value}) === null ? undefined : from_{sort}({value})"),
                Mult::One => format!("from_{sort}({value})"),
            };
            match &relation.shape {
                Shape::Unary { .. } => {
                    from.push(format!(
                        "    {field}: {},",
                        held_from(&format!("o.{field}"))
                    ));
                    to.push(match mult {
                        Mult::Set | Mult::Some => {
                            format!("    {field}: [...x.{field}].map(to_{sort}),")
                        }
                        Mult::Lone => format!(
                            "    {field}: x.{field} === undefined ? null : to_{sort}(x.{field}),"
                        ),
                        Mult::One => format!("    {field}: to_{sort}(x.{field}),"),
                    });
                }
                Shape::Binary { from: domain, .. } => {
                    let insert = match mult {
                        Mult::Lone => {
                            format!("if (v !== null) m.set({}(k), from_{sort}(v));", key(domain))
                        }
                        _ => format!("m.set({}(k), {});", key(domain), held_from("v")),
                    };
                    from.push(format!(
                        "    {field}: (() => {{\n      const m = new Map();\n      for (const [k, v] of Object.entries(o.{field} as Record<string, unknown>)) {insert}\n      return m;\n    }})(),"
                    ));
                    let present = match mult {
                        Mult::Set | Mult::Some => format!("[...v].map(to_{sort})"),
                        _ => format!("to_{sort}(v)"),
                    };
                    let missing = match mult {
                        Mult::Set | Mult::Some => "[]",
                        _ => "null",
                    };
                    to.push(format!(
                        "    {field}: Object.fromEntries({}.map((k) => {{\n      const v = x.{field}.get(k as never);\n      return [String(k), v === undefined ? {missing} : {present}];\n    }})),",
                        all(domain)
                    ));
                }
            }
        }
        converters.push_str(&format!(
            "export function {lower}FromJson(v: unknown): {name} {{\n  const o = v as Record<string, unknown>;\n  return {{\n{}\n  }};\n}}\nexport function {lower}ToJson(x: {name}): unknown {{\n  return {{\n{}\n  }};\n}}\n",
            from.join("\n"),
            to.join("\n"),
            lower = name.to_lowercase()
        ));
    }
    let variants: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let params: Vec<String> = action
                .params
                .iter()
                .map(|(param, sort)| {
                    format!(
                        "readonly {}: {}",
                        command_argument_key(param),
                        ts_type(sort)
                    )
                })
                .collect();
            let mut parts = vec![format!("readonly kind: \"{}\"", action.name)];
            parts.extend(params);
            let notes: String = domain_notes(action)
                .iter()
                .map(|note| format!("  /** {note} */\n"))
                .collect();
            format!("{notes}  | {{ {} }}", parts.join("; "))
        })
        .collect();
    if variants.is_empty() {
        out.push_str("export type Command = never;\n");
    } else {
        out.push_str(&format!(
            "export type Command =\n{};\n",
            variants.join("\n")
        ));
    }
    let results: Vec<(&str, &idealis_syntax::ActionResult)> = model
        .actions
        .iter()
        .filter_map(|action| Some((action.name.as_str(), action.result.as_ref()?)))
        .collect();
    if !results.is_empty() {
        let variants: Vec<String> = results
            .iter()
            .map(|(action, result)| {
                format!(
                    "  /** {} */\n  | {{ readonly kind: \"{action}\"; readonly result: {} }}",
                    result.name,
                    ts_result(&result.shape)
                )
            })
            .collect();
        out.push_str(&format!(
            "/** What an accepted command returns, for the behaviors that have a result. */\nexport type Returned =\n{};\n",
            variants.join("\n")
        ));
    }
    if !runtime {
        return out;
    }
    let cases: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let params: Vec<String> = action
                .params
                .iter()
                .map(|(param, sort)| {
                    let key = command_argument_key(param);
                    format!(", {key}: from_{sort}(o.{key})")
                })
                .collect();
            format!(
                "    case \"{0}\":\n      return {{ kind: \"{0}\"{1} }};",
                action.name,
                params.concat()
            )
        })
        .collect();
    converters.push_str(&format!(
        "export function commandFromJson(v: unknown): Command {{\n  const o = v as Record<string, unknown>;\n  switch (o.kind) {{\n{}\n    default:\n      throw new Error(`no action ${{String(o.kind)}}`);\n  }}\n}}\n",
        cases.join("\n")
    ));
    let (note, answer) = if results.is_empty() {
        (
            "Applies the command when its guards hold, and says whether it did.",
            "boolean",
        )
    } else {
        converters.push_str(&typescript_results(&results));
        (
            "Applies the command when its guards hold: false when they do not, else true or what the behavior returns.",
            "boolean | Returned",
        )
    };
    out.push_str(&format!(
        "/** An implementation of the model: it keeps the state and applies commands. */\n\
         export interface Domain {{\n  readonly state: State;\n  /** {note} */\n  apply(command: Command): {answer};\n}}\n\
         export type Create = (config: Config) => Domain;\n\n",
    ));
    out.push_str(&converters);
    let serve = "\n/** Serves idealis-check's JSON Lines driver protocol on stdin and stdout. */\n\
         export function serve(create: Create): void {\n  let domain: Domain | undefined;\n  const lines = createInterface({ input: process.stdin });\n  lines.on(\"line\", (line) => {\n    let reply: unknown;\n    try {\n      const message = JSON.parse(line) as { op: string; config?: unknown; command?: unknown };\n      if (message.op === \"reset\") {\n        domain = create(configFromJson(message.config));\n        reply = { state: stateToJson(domain.state) };\n      } else if (message.op === \"apply\" && domain !== undefined) {\n        const accepted = domain.apply(commandFromJson(message.command));\n        reply = { accepted, state: stateToJson(domain.state) };\n      } else {\n        reply = { error: `unexpected message: ${line}` };\n      }\n    } catch (error) {\n      reply = { error: String(error) };\n    }\n    process.stdout.write(`${JSON.stringify(reply)}\\n`);\n  });\n}\n";
    if results.is_empty() {
        out.push_str(serve);
    } else {
        // The reply carries the result beside the acceptance (#395).
        let plain = "        const accepted = domain.apply(commandFromJson(message.command));\n        reply = { accepted, state: stateToJson(domain.state) };\n";
        let answered = "        const command = commandFromJson(message.command);\n        const answer = domain.apply(command);\n        const result = answer === false ? {} : resultToJson(command, answer);\n        reply = { accepted: answer !== false, ...result, state: stateToJson(domain.state) };\n";
        debug_assert!(serve.contains(plain));
        out.push_str(&serve.replace(plain, answered));
    }
    out
}

/// The TypeScript type of a result: `undefined` for no value of `lone T`.
fn ts_result(shape: &Shape) -> String {
    let (sort, mult) = target(shape);
    match mult {
        Mult::Set | Mult::Some => format!("ReadonlySet<{}>", ts_type(sort)),
        Mult::Lone => format!("{} | undefined", ts_type(sort)),
        Mult::One => ts_type(sort),
    }
}

/// `resultToJson`, which checks that an accepted command with a result
/// returned its own (#395).
fn typescript_results(results: &[(&str, &idealis_syntax::ActionResult)]) -> String {
    let cases: Vec<String> = results
        .iter()
        .map(|(action, result)| {
            let (sort, mult) = target(&result.shape);
            let value = match mult {
                Mult::Set | Mult::Some => format!("[...answer.result].map(to_{sort})"),
                Mult::Lone => {
                    format!("answer.result === undefined ? null : to_{sort}(answer.result)")
                }
                Mult::One => format!("to_{sort}(answer.result)"),
            };
            format!(
                "    case \"{action}\":\n      if (answer === true || answer.kind !== \"{action}\") throw new Error(\"{action} returns {}: answer {{ kind: \\\"{action}\\\", result }}\");\n      return {{ result: {value} }};",
                result.name
            )
        })
        .collect();
    format!(
        "function resultToJson(command: Command, answer: true | Returned): {{ readonly result?: unknown }} {{\n  switch (command.kind) {{\n{}\n    default:\n      return {{}};\n  }}\n}}\n",
        cases.join("\n")
    )
}

fn capital(name: &str) -> String {
    let mut chars = name.chars();
    chars.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// The Go type of an element of a sort.
fn go_type(sort: &str) -> String {
    match sort {
        INT => "int64".into(),
        NAT => "uint64".into(),
        BOOL => "bool".into(),
        other => other.into(),
    }
}

fn go_relation(shape: &Shape) -> String {
    let held = |sort: &str, mult: Mult| match mult {
        Mult::Set | Mult::Some => format!("Set[{}]", go_type(sort)),
        Mult::Lone => format!("*{}", go_type(sort)),
        Mult::One => go_type(sort),
    };
    match shape {
        Shape::Unary { sig, mult } => held(sig, *mult),
        Shape::Binary { from, to, mult } => {
            let value = match mult {
                Mult::Lone | Mult::One => go_type(to),
                _ => format!("Set[{}]", go_type(to)),
            };
            format!("map[{}]{value}", go_type(from))
        }
    }
}

/// Brace depth, ignoring braces in strings, raw strings and comments.
fn braces(line: &str) -> (usize, usize) {
    let (mut opens, mut closes) = (0usize, 0usize);
    let mut quote: Option<char> = None;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == '\\' && q == '"' {
                    chars.next();
                } else if c == q {
                    quote = None;
                }
            }
            None => match c {
                '"' | '`' => quote = Some(c),
                '/' if chars.peek() == Some(&'/') => break,
                '{' | '(' => opens += 1,
                '}' | ')' => {
                    if opens > 0 {
                        opens -= 1;
                    } else {
                        closes += 1;
                    }
                }
                _ => {}
            },
        }
    }
    (opens, closes)
}

/// The gofmt layout of the generated text: indentation by brace depth,
/// `case` one level out, and aligned columns in struct and const blocks.
fn gofmt(text: &str) -> String {
    let mut depth = 0usize;
    let mut lines: Vec<String> = Vec::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            // gofmt drops a blank line right after an opening brace.
            if !lines.last().is_some_and(|last| last.ends_with('{')) {
                lines.push(String::new());
            }
            continue;
        }
        let (opens, closes) = braces(line);
        let starts_closed = line.starts_with('}') || line.starts_with(')');
        let level = if starts_closed {
            depth.saturating_sub(1)
        } else {
            depth
        };
        let level = if line.starts_with("case ") || line.starts_with("default:") {
            level.saturating_sub(1)
        } else {
            level
        };
        lines.push(format!("{}{line}", "\t".repeat(level)));
        depth = depth + opens - closes.min(depth + opens);
    }
    // Align columns in runs of field or constant lines.
    let mut out: Vec<String> = Vec::new();
    let mut index = 0;
    let field = |line: &str| -> Option<(String, Vec<String>)> {
        let indentation: String = line.chars().take_while(|c| *c == '\t').collect();
        let body = line.trim_start();
        let words: Vec<String> = body.split(' ').map(str::to_owned).collect();
        let simple = words.len() >= 2
            && words[0].chars().all(|c| c.is_alphanumeric() || c == '_')
            && !matches!(
                words[0].as_str(),
                "return"
                    | "if"
                    | "for"
                    | "func"
                    | "var"
                    | "case"
                    | "switch"
                    | "type"
                    | "panic"
                    | "default"
                    | "else"
                    | "go"
                    | "package"
                    | "import"
            )
            && !body.contains(":=")
            && !body.ends_with('{')
            && !body.contains('(')
            && (words.len() == 2 || words[2] == "=" || words[2].starts_with('`'));
        simple.then_some((indentation, words))
    };
    while index < lines.len() {
        let Some((indentation, _)) = field(&lines[index]) else {
            out.push(lines[index].clone());
            index += 1;
            continue;
        };
        let mut run = Vec::new();
        while index < lines.len() {
            match field(&lines[index]) {
                Some((level, words)) if level == indentation => {
                    run.push(words);
                    index += 1;
                }
                _ => break,
            }
        }
        let columns = run.iter().map(Vec::len).max().unwrap_or(0);
        let mut widths = vec![0usize; columns];
        for words in &run {
            for (column, word) in words.iter().enumerate().take(words.len() - 1) {
                widths[column] = widths[column].max(word.chars().count());
            }
        }
        for words in run {
            let mut line = indentation.clone();
            for (column, word) in words.iter().enumerate() {
                if column + 1 == words.len() {
                    line.push_str(word);
                } else {
                    line.push_str(word);
                    line.push_str(&" ".repeat(widths[column] - word.chars().count() + 1));
                }
            }
            out.push(line);
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// A Go package (plan 0104): the sorts as types, `Config`, `State`, the
/// `Command` structs, the model's interface with one method per action,
/// strict JSON decoders, and `Serve`, idealis-check's JSON Lines driver.
pub fn go(model: &Model, package: &str) -> String {
    gofmt(&go_text(model, package))
}

fn go_text(model: &Model, package: &str) -> String {
    let model = &*presented(model);
    let mut out = format!(
        "// Code generated by idealis-model from the model {} (plans 0102, 0104). DO NOT EDIT.\n\n\
         package {package}\n\n\
         import (\n\t\"bufio\"\n\t\"bytes\"\n\t\"encoding/json\"\n\t\"fmt\"\n\t\"io\"\n\t\"strconv\"\n\t\"strings\"\n)\n\n\
         var _ = strconv.Itoa\nvar _ = strings.HasPrefix\n\n\
         // Set is a set of atoms or values.\ntype Set[T comparable] map[T]struct{{}}\n\n\
         // object decodes a JSON object with exactly the given fields.\n\
         func object(raw json.RawMessage, names ...string) (map[string]json.RawMessage, error) {{\n\
         \tvar fields map[string]json.RawMessage\n\
         \tif err := json.Unmarshal(raw, &fields); err != nil || fields == nil {{\n\t\treturn nil, fmt.Errorf(\"not an object: %s\", raw)\n\t}}\n\
         \tif len(fields) != len(names) {{\n\t\treturn nil, fmt.Errorf(\"want the fields %v: %s\", names, raw)\n\t}}\n\
         \tfor _, name := range names {{\n\t\tif _, ok := fields[name]; !ok {{\n\t\t\treturn nil, fmt.Errorf(\"missing %s: %s\", name, raw)\n\t\t}}\n\t}}\n\
         \treturn fields, nil\n}}\n\n\
         func array(raw json.RawMessage) ([]json.RawMessage, error) {{\n\
         \tvar items []json.RawMessage\n\
         \tif err := json.Unmarshal(raw, &items); err != nil || items == nil {{\n\t\treturn nil, fmt.Errorf(\"not an array: %s\", raw)\n\t}}\n\
         \treturn items, nil\n}}\n\n\
         func isNull(raw json.RawMessage) bool {{ return bytes.Equal(bytes.TrimSpace(raw), []byte(\"null\")) }}\n\n\
         func encodeInt(x int64) any {{ return x }}\n\n\
         func decodeInt(raw json.RawMessage) (int64, error) {{\n\tvar x int64\n\tif err := json.Unmarshal(raw, &x); err != nil {{\n\t\treturn 0, fmt.Errorf(\"not an integer: %s\", raw)\n\t}}\n\treturn x, nil\n}}\n\n\
         func encodeBool(x bool) any {{ return x }}\n\n\
         func decodeBool(raw json.RawMessage) (bool, error) {{\n\tvar x bool\n\tif err := json.Unmarshal(raw, &x); err != nil {{\n\t\treturn false, fmt.Errorf(\"not a boolean: %s\", raw)\n\t}}\n\treturn x, nil\n}}\n\n\
         func keyBool(x bool) string {{ return strconv.FormatBool(x) }}\n\n\
         func decodeBoolKey(s string) (bool, error) {{\n\tswitch s {{\n\tcase \"true\":\n\t\treturn true, nil\n\tcase \"false\":\n\t\treturn false, nil\n\t}}\n\treturn false, fmt.Errorf(\"not a Bool key: %q\", s)\n}}\n\n\
         func allBool() []bool {{ return []bool{{false, true}} }}\n\n",
        model.name
    );
    if model.uses_nat() {
        out.push_str(
            "func encodeNat(x uint64) any { return x }\n\n\
             func decodeNat(raw json.RawMessage) (uint64, error) {\n\tvar x int64\n\tif isNull(raw) || json.Unmarshal(raw, &x) != nil || x < 0 {\n\t\treturn 0, fmt.Errorf(\"not a Nat: %s\", raw)\n\t}\n\treturn uint64(x), nil\n}\n\n",
        );
    }
    // Atom sorts share key, decodeKey, encode, decode and all.
    let atom_codec = |name: &str| {
        format!(
            "func encode{name}(x {name}) any {{ return key{name}(x) }}\n\n\
             func decode{name}(raw json.RawMessage) ({name}, error) {{\n\tvar s string\n\tif err := json.Unmarshal(raw, &s); err != nil {{\n\t\tvar zero {name}\n\t\treturn zero, fmt.Errorf(\"{name}: not a string: %s\", raw)\n\t}}\n\treturn decode{name}Key(s)\n}}\n\n"
        )
    };
    for sig in &model.sigs {
        let size = model.scope.sizes[sig];
        let all: Vec<String> = (0..size).map(|index| index.to_string()).collect();
        if model.sig_members.contains_key(sig) {
            let names: Vec<String> = model.sig_atom_names(sig).iter().map(|n| quote(n)).collect();
            out.push_str(&format!(
                "// {sig} is an atom of the signature {sig}.\ntype {sig} uint8\n\n\
                 var names{sig} = []string{{{}}}\n\n\
                 func key{sig}(x {sig}) string {{ return names{sig}[x] }}\n\n\
                 func decode{sig}Key(s string) ({sig}, error) {{\n\tfor n, name := range names{sig} {{\n\t\tif name == s {{\n\t\t\treturn {sig}(n), nil\n\t\t}}\n\t}}\n\treturn 0, fmt.Errorf(\"not a {sig}: %q\", s)\n}}\n\n\
                 func all{sig}() []{sig} {{ return []{sig}{{{}}} }}\n\n{}",
                names.join(", "),
                all.join(", "),
                atom_codec(sig)
            ));
            continue;
        }
        out.push_str(&format!(
            "// {sig} is an atom of the signature {sig}.\ntype {sig} uint8\n\n\
             func key{sig}(x {sig}) string {{ return \"{sig}\" + strconv.Itoa(int(x)) }}\n\n\
             func decode{sig}Key(s string) ({sig}, error) {{\n\tn, err := strconv.Atoi(strings.TrimPrefix(s, \"{sig}\"))\n\tif err != nil || n < 0 || n >= {size} || key{sig}({sig}(n)) != s {{\n\t\treturn 0, fmt.Errorf(\"not a {sig}: %q\", s)\n\t}}\n\treturn {sig}(n), nil\n}}\n\n\
             func all{sig}() []{sig} {{ return []{sig}{{{}}} }}\n\n{}",
            all.join(", "),
            atom_codec(sig)
        ));
    }
    for (name, members) in &model.enums {
        if name == BOOL {
            continue;
        }
        let constants: Vec<String> = members
            .iter()
            .map(|m| format!("\t{name}{m} {name} = \"{m}\""))
            .collect();
        let all: Vec<String> = members.iter().map(|m| format!("{name}{m}")).collect();
        out.push_str(&format!(
            "// {name} is an enum.\ntype {name} string\n\nconst (\n{}\n)\n\n\
             func key{name}(x {name}) string {{ return string(x) }}\n\n\
             func decode{name}Key(s string) ({name}, error) {{\n\tfor _, x := range all{name}() {{\n\t\tif string(x) == s {{\n\t\t\treturn x, nil\n\t\t}}\n\t}}\n\treturn \"\", fmt.Errorf(\"not a {name}: %q\", s)\n}}\n\n\
             func all{name}() []{name} {{\n\treturn []{name}{{{}}}\n}}\n\n{}",
            constants.join("\n"),
            all.join(", "),
            atom_codec(name)
        ));
    }
    for (name, children) in &model.sums {
        let marks: String = children
            .iter()
            .map(|c| format!("func ({c}) is{name}() {{}}\n\n"))
            .collect();
        let keys: Vec<String> = children
            .iter()
            .map(|c| format!("\tcase {c}:\n\t\treturn key{c}(v)"))
            .collect();
        let decoders: Vec<String> = children
            .iter()
            .map(|c| {
                format!("\tif v, err := decode{c}Key(s); err == nil {{\n\t\treturn v, nil\n\t}}")
            })
            .collect();
        let alls: Vec<String> = children
            .iter()
            .map(|c| format!("\tfor _, x := range all{c}() {{\n\t\tall = append(all, x)\n\t}}"))
            .collect();
        out.push_str(&format!(
            "// {name} is one of {}.\ntype {name} interface{{ is{name}() }}\n\n{marks}\
             func key{name}(x {name}) string {{\n\tswitch v := x.(type) {{\n{}\n\t}}\n\tpanic(\"not a {name}\")\n}}\n\n\
             func decode{name}Key(s string) ({name}, error) {{\n{}\n\treturn nil, fmt.Errorf(\"not a {name}: %q\", s)\n}}\n\n\
             func all{name}() []{name} {{\n\tvar all []{name}\n{}\n\treturn all\n}}\n\n{}",
            children.join(", "),
            keys.join("\n"),
            decoders.join("\n"),
            alls.join("\n"),
            atom_codec(name)
        ));
    }
    structured::go(model, &mut out);
    for record in &model.records {
        let name = &record.name;
        let fields: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| format!("\t{} {}", capital(field), go_type(sort)))
            .collect();
        let encoded: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| format!("\"{field}\": encode{sort}(x.{})", capital(field)))
            .collect();
        let names: Vec<String> = record.fields.iter().map(|(f, _)| quote(f)).collect();
        let decoded: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| {
                format!(
                    "\tif x.{0}, err = decode{sort}(fields[\"{field}\"]); err != nil {{\n\t\treturn x, fmt.Errorf(\"{name}.{field}: %w\", err)\n\t}}",
                    capital(field)
                )
            })
            .collect();
        let refinement = refinement_test(record, RefinementTarget::Go);
        let validate = if refinement.is_empty() {
            String::new()
        } else {
            format!(
                "\tif !({refinement}) {{\n\t\treturn {name}{{}}, fmt.Errorf(\"{name}: violates where constraint\")\n\t}}\n"
            )
        };
        if !record.refinements.is_empty() {
            out.push_str(&format!("// Decode{name} checks the value at the input boundary.\nfunc Decode{name}(raw json.RawMessage) ({name}, error) {{ return decode{name}(raw) }}\n\n"));
        }
        // gofmt keeps a function on one line up to 100 characters of header
        // and body.
        let header = format!("func encode{name}(x {name}) any");
        let body = format!("return map[string]any{{{}}}", encoded.join(", "));
        let encoder = if header.chars().count() + body.chars().count() <= 100 {
            format!("{header} {{ {body} }}")
        } else {
            format!("{header} {{\n\t{body}\n}}")
        };
        out.push_str(&format!(
            "// {name} is a record, equal when its fields are.\ntype {name} struct {{\n{}\n}}\n\n\
             {encoder}\n\n\
             func decode{name}(raw json.RawMessage) ({name}, error) {{\n\tvar x {name}\n\tfields, err := object(raw, {})\n\tif err != nil {{\n\t\treturn x, fmt.Errorf(\"{name}: %w\", err)\n\t}}\n{}\n{validate}\treturn x, nil\n}}\n\n",
            fields.join("\n"),
            names.join(", "),
            decoded.join("\n")
        ));
    }
    // Config and State.
    for var in [false, true] {
        let name = if var { "State" } else { "Config" };
        let relations: Vec<_> = model.relations.iter().filter(|r| r.var == var).collect();
        let fields: Vec<String> = relations
            .iter()
            .map(|r| format!("\t{} {}", capital(&r.name), go_relation(&r.shape)))
            .collect();
        let mut encode = Vec::new();
        let mut decode = Vec::new();
        for relation in &relations {
            let field = capital(&relation.name);
            let json = &relation.name;
            let (sort, mult) = target(&relation.shape);
            let held_encode = |value: &str| match mult {
                Mult::Set | Mult::Some => format!(
                    "func() any {{\n\t\titems := []any{{}}\n\t\tfor e := range {value} {{\n\t\t\titems = append(items, encode{sort}(e))\n\t\t}}\n\t\treturn items\n\t}}()"
                ),
                Mult::Lone => format!(
                    "func() any {{\n\t\tif {value} == nil {{\n\t\t\treturn nil\n\t\t}}\n\t\treturn encode{sort}(*{value})\n\t}}()"
                ),
                Mult::One => format!("encode{sort}({value})"),
            };
            // Decodes `raw` into `target`, returning an error from the
            // surrounding function.
            let held_decode = |raw: &str, assign: &str| match mult {
                Mult::Set | Mult::Some => format!(
                    "items, err := array({raw})\n\tif err != nil {{\n\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t}}\n\tset := Set[{t}]{{}}\n\tfor _, item := range items {{\n\t\te, err := decode{sort}(item)\n\t\tif err != nil {{\n\t\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t\t}}\n\t\tset[e] = struct{{}}{{}}\n\t}}\n\t{assign}set",
                    t = go_type(sort)
                ),
                Mult::Lone => format!(
                    "if !isNull({raw}) {{\n\t\te, err := decode{sort}({raw})\n\t\tif err != nil {{\n\t\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t\t}}\n\t\t{assign}&e\n\t}}"
                ),
                Mult::One => format!(
                    "e, err := decode{sort}({raw})\n\tif err != nil {{\n\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t}}\n\t{assign}e"
                ),
            };
            match &relation.shape {
                Shape::Unary { .. } => {
                    encode.push(format!(
                        "\tm[\"{json}\"] = {}",
                        held_encode(&format!("x.{field}"))
                    ));
                    decode.push(format!(
                        "\t{{\n\t{}\n\t}}",
                        indent(
                            &held_decode(&format!("fields[\"{json}\"]"), &format!("x.{field} = ")),
                            1
                        )
                        .replace("\n ", "\n\t")
                        .trim_start()
                    ));
                }
                Shape::Binary { from: domain, .. } => {
                    let missing = match mult {
                        Mult::Set | Mult::Some => "[]any{}",
                        _ => "nil",
                    };
                    let present = match mult {
                        Mult::Set | Mult::Some => held_encode("v"),
                        _ => format!("encode{sort}(v)"),
                    };
                    let value_type = match mult {
                        Mult::Lone | Mult::One => go_type(sort),
                        _ => format!("Set[{}]", go_type(sort)),
                    };
                    encode.push(format!(
                        "\t{{\n\t\tr := map[string]any{{}}\n\t\tfor _, k := range all{domain}() {{\n\t\t\tif v, ok := x.{field}[k]; ok {{\n\t\t\t\tr[key{domain}(k)] = {}\n\t\t\t}} else {{\n\t\t\t\tr[key{domain}(k)] = {missing}\n\t\t\t}}\n\t\t}}\n\t\tm[\"{json}\"] = r\n\t}}",
                        present.replace("\n", "\n\t\t\t")
                    ));
                    let inner = match mult {
                        Mult::Lone => format!(
                            "if !isNull(raw) {{\n\t\t\te, err := decode{sort}(raw)\n\t\t\tif err != nil {{\n\t\t\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t\t\t}}\n\t\t\tr[k] = e\n\t\t}}"
                        ),
                        Mult::One => format!(
                            "e, err := decode{sort}(raw)\n\t\tif err != nil {{\n\t\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t\t}}\n\t\tr[k] = e"
                        ),
                        _ => format!(
                            "items, err := array(raw)\n\t\tif err != nil {{\n\t\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t\t}}\n\t\tset := Set[{t}]{{}}\n\t\tfor _, item := range items {{\n\t\t\te, err := decode{sort}(item)\n\t\t\tif err != nil {{\n\t\t\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t\t\t}}\n\t\t\tset[e] = struct{{}}{{}}\n\t\t}}\n\t\tr[k] = set",
                            t = go_type(sort)
                        ),
                    };
                    decode.push(format!(
                        "\t{{\n\t\tvar names []string\n\t\tfor _, k := range all{domain}() {{\n\t\t\tnames = append(names, key{domain}(k))\n\t\t}}\n\t\tentries, err := object(fields[\"{json}\"], names...)\n\t\tif err != nil {{\n\t\t\treturn x, fmt.Errorf(\"{json}: %w\", err)\n\t\t}}\n\t\tr := map[{}]{value_type}{{}}\n\t\tfor _, k := range all{domain}() {{\n\t\t\traw := entries[key{domain}(k)]\n\t\t{}\n\t\t}}\n\t\tx.{field} = r\n\t}}",
                        go_type(domain),
                        inner
                    ));
                }
            }
        }
        let names: Vec<String> = relations.iter().map(|r| quote(&r.name)).collect();
        let fields_line = if relations.is_empty() {
            String::new()
        } else {
            fields.join("\n")
        };
        out.push_str(&format!(
            "// {name} holds the model's {}.\ntype {name} struct {{\n{fields_line}\n}}\n\n\
             // Encode writes the JSON form shared with the other bindings.\n\
             func (x {name}) Encode() map[string]any {{\n\tm := map[string]any{{}}\n{}\n\treturn m\n}}\n\n\
             // Decode{name} reads the JSON form, rejecting unknown and missing fields.\n\
             func Decode{name}(raw json.RawMessage) ({name}, error) {{\n\tvar x {name}\n\tfields, err := object(raw{})\n\tif err != nil {{\n\t\treturn x, fmt.Errorf(\"{name}: %w\", err)\n\t}}\n\t_ = fields\n{}\n\treturn x, nil\n}}\n\n",
            if var { "state (vars)" } else { "configuration (rels)" },
            encode.join("\n"),
            names.iter().map(|n| format!(", {n}")).collect::<String>(),
            decode.join("\n")
        ));
    }
    // Commands.
    out.push_str(
        "// Command is one action with its arguments.\ntype Command interface{ isCommand() }\n\n",
    );
    let mut cases = Vec::new();
    let mut methods = Vec::new();
    let mut applies = Vec::new();
    let mut answers = Vec::new();
    for action in &model.actions {
        let type_name = format!("Command{}", capital(&action.name));
        let fields: Vec<String> = action
            .params
            .iter()
            .map(|(param, sort)| format!("\t{} {}", capital(param), go_type(sort)))
            .collect();
        out.push_str(&format!(
            "// {type_name} is the action {}.\ntype {type_name} struct {{\n{}\n}}\n\nfunc ({type_name}) isCommand() {{}}\n\n",
            action.name,
            fields.join("\n")
        ));
        let mut names = vec![quote("kind")];
        names.extend(
            action
                .params
                .iter()
                .map(|(p, _)| quote(command_argument_key(p))),
        );
        let decoded: Vec<String> = action
            .params
            .iter()
            .map(|(param, sort)| {
                format!(
                    "\t\tif c.{0}, err = decode{sort}(fields[\"{key}\"]); err != nil {{\n\t\t\treturn nil, fmt.Errorf(\"{1}.{param}: %w\", err)\n\t\t}}",
                    capital(param),
                    action.name,
                    key = command_argument_key(param)
                )
            })
            .collect();
        cases.push(format!(
            "\tcase \"{0}\":\n\t\tfields, err := object(raw, {1})\n\t\tif err != nil {{\n\t\t\treturn nil, fmt.Errorf(\"{0}: %w\", err)\n\t\t}}\n\t\t_ = fields\n\t\tvar c {type_name}\n{2}\n\t\treturn c, nil",
            action.name,
            names.join(", "),
            decoded.join("\n")
        ));
        let params: Vec<String> = action
            .params
            .iter()
            .map(|(param, sort)| format!("{param} {}", go_type(sort)))
            .collect();
        let notes: String = domain_notes(action)
            .iter()
            .map(|note| format!("\n\t// {note}"))
            .collect();
        methods.push(match &action.result {
            None => format!(
                "\t// {} applies the action when its guards hold, and says whether it did.{notes}\n\t{}({}) bool",
                capital(&action.name),
                capital(&action.name),
                params.join(", ")
            ),
            Some(result) => format!(
                "\t// {} applies the action when its guards hold, and returns {} and whether it did.{notes}\n\t{}({}) ({}, bool)",
                capital(&action.name),
                result.name,
                capital(&action.name),
                params.join(", "),
                go_relation(&result.shape)
            ),
        });
        let args: Vec<String> = action
            .params
            .iter()
            .map(|(param, _)| format!("c.{}", capital(param)))
            .collect();
        let call = format!("domain.{}({})", capital(&action.name), args.join(", "));
        applies.push(match returned(action) {
            None => format!("\tcase {type_name}:\n\t\treturn {call}"),
            Some(_) => {
                format!("\tcase {type_name}:\n\t\t_, accepted := {call}\n\t\treturn accepted")
            }
        });
        answers.push(match returned(action) {
            None => format!("\tcase {type_name}:\n\t\tanswer[\"accepted\"] = {call}"),
            Some((sort, mult)) => {
                let result = match mult {
                    Mult::Set | Mult::Some => format!(
                        "items := []any{{}}\n\t\t\tfor e := range v {{\n\t\t\t\titems = append(items, encode{sort}(e))\n\t\t\t}}\n\t\t\tanswer[\"result\"] = items"
                    ),
                    Mult::Lone => format!(
                        "answer[\"result\"] = nil\n\t\t\tif v != nil {{\n\t\t\t\tanswer[\"result\"] = encode{sort}(*v)\n\t\t\t}}"
                    ),
                    Mult::One => format!("answer[\"result\"] = encode{sort}(v)"),
                };
                format!(
                    "\tcase {type_name}:\n\t\tif v, ok := {call}; ok {{\n\t\t\tanswer[\"accepted\"] = true\n\t\t\t{result}\n\t\t}}"
                )
            }
        });
    }
    out.push_str(&format!(
        "// DecodeCommand reads `{{\"kind\": action, param: value}}`.\n\
         func DecodeCommand(raw json.RawMessage) (Command, error) {{\n\tvar head struct {{\n\t\tKind string `json:\"kind\"`\n\t}}\n\tif err := json.Unmarshal(raw, &head); err != nil {{\n\t\treturn nil, fmt.Errorf(\"Command: %w\", err)\n\t}}\n\tswitch head.Kind {{\n{}\n\t}}\n\treturn nil, fmt.Errorf(\"no action %q\", head.Kind)\n}}\n\n",
        cases.join("\n")
    ));
    let model_name = &model.name;
    let dispatch = if applies.is_empty() {
        "command.(type)"
    } else {
        "c := command.(type)"
    };
    let (answer, reply) = if has_results(model) {
        (
            format!(
                "// Answer runs a command on an implementation and gives its reply without the state:\n// whether it was accepted, and what an accepted action returns.\n\
                 func Answer(domain {model_name}, command Command) map[string]any {{\n\tanswer := map[string]any{{\"accepted\": false}}\n\tswitch {dispatch} {{\n{}\n\tdefault:\n\t\tpanic(\"unknown command\")\n\t}}\n\treturn answer\n}}\n\n",
                answers.join("\n")
            ),
            "\t\t\t\tanswer := Answer(domain, command)\n\t\t\t\tanswer[\"state\"] = domain.State().Encode()\n\t\t\t\treply = answer",
        )
    } else {
        (
            String::new(),
            "\t\t\t\taccepted := Apply(domain, command)\n\t\t\t\treply = map[string]any{\"accepted\": accepted, \"state\": domain.State().Encode()}",
        )
    };
    out.push_str(&format!(
        "// {model_name} is the model: an implementation keeps the state and applies the actions.\n\
         type {model_name} interface {{\n\tState() State\n{}\n}}\n\n\
         // Apply runs a command on an implementation.\n\
         func Apply(domain {model_name}, command Command) bool {{\n\tswitch {dispatch} {{\n{}\n\t}}\n\tpanic(\"unknown command\")\n}}\n\n\
         {answer}\
         // Serve speaks idealis-check's JSON Lines driver protocol.\n\
         func Serve(create func(Config) {model_name}, in io.Reader, out io.Writer) error {{\n\
         \tscanner := bufio.NewScanner(in)\n\tscanner.Buffer(make([]byte, 1<<20), 1<<26)\n\tencoder := json.NewEncoder(out)\n\tvar domain {model_name}\n\
         \tfor scanner.Scan() {{\n\t\tvar message struct {{\n\t\t\tOp      string          `json:\"op\"`\n\t\t\tConfig  json.RawMessage `json:\"config\"`\n\t\t\tCommand json.RawMessage `json:\"command\"`\n\t\t}}\n\
         \t\tvar reply any\n\
         \t\tif err := json.Unmarshal(scanner.Bytes(), &message); err != nil {{\n\t\t\treply = map[string]any{{\"error\": err.Error()}}\n\t\t}} else if message.Op == \"reset\" {{\n\
         \t\t\tif config, err := DecodeConfig(message.Config); err != nil {{\n\t\t\t\treply = map[string]any{{\"error\": err.Error()}}\n\t\t\t}} else {{\n\t\t\t\tdomain = create(config)\n\t\t\t\treply = map[string]any{{\"state\": domain.State().Encode()}}\n\t\t\t}}\n\
         \t\t}} else if message.Op == \"apply\" && domain != nil {{\n\
         \t\t\tif command, err := DecodeCommand(message.Command); err != nil {{\n\t\t\t\treply = map[string]any{{\"error\": err.Error()}}\n\t\t\t}} else {{\n{reply}\n\t\t\t}}\n\
         \t\t}} else {{\n\t\t\treply = map[string]any{{\"error\": \"unexpected message\"}}\n\t\t}}\n\
         \t\tif err := encoder.Encode(reply); err != nil {{\n\t\t\treturn err\n\t\t}}\n\t}}\n\treturn scanner.Err()\n}}\n",
        methods.join("\n"),
        applies.join("\n")
    ));
    out
}

/// The MoonBit type of an element of a sort.
fn mbt_type(sort: &str) -> String {
    match sort {
        INT | NAT => "Int64".into(),
        BOOL => "Bool".into(),
        other => other.into(),
    }
}

fn mbt_relation(shape: &Shape) -> String {
    let held = |sort: &str, mult: Mult| match mult {
        Mult::Set | Mult::Some => format!("Set[{}]", mbt_type(sort)),
        Mult::Lone => format!("{}?", mbt_type(sort)),
        Mult::One => mbt_type(sort),
    };
    match shape {
        Shape::Unary { sig, mult } => held(sig, *mult),
        Shape::Binary { from, to, mult } => {
            let value = match mult {
                Mult::Lone | Mult::One => mbt_type(to),
                _ => format!("Set[{}]", mbt_type(to)),
            };
            format!("Map[{}, {value}]", mbt_type(from))
        }
    }
}

/// The lower-case name of a sort's codec functions.
fn mbt_codec(sort: &str) -> String {
    sort.to_lowercase()
}

/// A MoonBit package (plan 0105): the sorts as types, `Config`, `State`,
/// `Command`, the model's trait with one method per action, strict JSON
/// decoders, and `Server::handle`, one line of idealis-check's JSON Lines driver
/// protocol. Input and output are left to the caller: core has no stdin.
pub fn moonbit(model: &Model) -> String {
    let model = &*presented(model);
    let block = |text: String| format!("///|\n{text}\n\n");
    let mut out = format!(
        "// Generated by idealis-model from the model {} (plans 0102, 0105). Do not edit.\n\n",
        model.name
    );
    out.push_str(&block(
        "/// A value that does not fit the model's JSON form.\n#derive(Debug)\npub suberror DecodeError {\n  DecodeError(String)\n}".into(),
    ));
    out.push_str(&block(
        "fn fields(v : Json, names : Array[String]) -> Map[String, Json] raise DecodeError {\n  guard v is Object(m) else { raise DecodeError(\"not an object: \\{v.stringify()}\") }\n  if m.length() != names.length() {\n    raise DecodeError(\"want the fields \\{names.join(\", \")}: \\{v.stringify()}\")\n  }\n  for name in names {\n    if !m.contains(name) {\n      raise DecodeError(\"missing \\{name}: \\{v.stringify()}\")\n    }\n  }\n  m\n}".into(),
    ));
    out.push_str(&block(
        "fn items(v : Json) -> Array[Json] raise DecodeError {\n  guard v is Array(items) else { raise DecodeError(\"not an array: \\{v.stringify()}\") }\n  items\n}".into(),
    ));
    out.push_str(&block(
        "fn encode_int(x : Int64) -> Json {\n  Json::number(x.to_double())\n}".into(),
    ));
    out.push_str(&block(
        "fn decode_int(v : Json) -> Int64 raise DecodeError {\n  guard v is Number(n, ..) && n == n.floor() else {\n    raise DecodeError(\"not an integer: \\{v.stringify()}\")\n  }\n  n.to_int64()\n}".into(),
    ));
    if model.uses_nat() {
        out.push_str(&block(
            "fn encode_nat(x : Int64) -> Json {\n  encode_int(x)\n}".into(),
        ));
        out.push_str(&block(
            "fn decode_nat(v : Json) -> Int64 raise DecodeError {\n  guard v is Number(n, ..) && n >= 0.0 && n <= 9007199254740991.0 else {\n    raise DecodeError(\"not a Nat: \\{v.stringify()}\")\n  }\n  decode_int(v)\n}".into(),
        ));
    }
    out.push_str(&block(
        "fn encode_bool(x : Bool) -> Json {\n  Json::boolean(x)\n}".into(),
    ));
    out.push_str(&block(
        "fn decode_bool(v : Json) -> Bool raise DecodeError {\n  match v {\n    True => true\n    False => false\n    _ => raise DecodeError(\"not a boolean: \\{v.stringify()}\")\n  }\n}".into(),
    ));
    out.push_str(&block(
        "fn key_bool(x : Bool) -> String {\n  x.to_string()\n}".into(),
    ));
    out.push_str(&block(
        "fn decode_bool_key(s : String) -> Bool raise DecodeError {\n  match s {\n    \"true\" => true\n    \"false\" => false\n    _ => raise DecodeError(\"not a Bool key: \\{s}\")\n  }\n}".into(),
    ));
    out.push_str(&block(
        "fn all_bool() -> Array[Bool] {\n  [false, true]\n}".into(),
    ));
    let derive = "#derive(Eq, Hash, Compare, Debug)";
    let atom_codec = |sort: &str| {
        let c = mbt_codec(sort);
        format!(
            "///|\nfn encode_{c}(x : {sort}) -> Json {{\n  Json::string(key_{c}(x))\n}}\n\n\
             ///|\nfn decode_{c}(v : Json) -> {sort} raise DecodeError {{\n  guard v is String(s) else {{\n    raise DecodeError(\"{sort}: not a string: \\{{v.stringify()}}\")\n  }}\n  decode_{c}_key(s)\n}}\n\n"
        )
    };
    for sig in &model.sigs {
        let c = mbt_codec(sig);
        let size = model.scope.sizes[sig];
        let all: Vec<String> = (0..size).map(|index| format!("{sig}({index})")).collect();
        out.push_str(&block(format!(
            "/// An atom of the signature {sig}.\n{derive}\npub(all) struct {sig}(Int32)"
        )));
        if model.sig_members.contains_key(sig) {
            let names: Vec<String> = model.sig_atom_names(sig).iter().map(|n| quote(n)).collect();
            out.push_str(&block(format!(
                "fn key_{c}(x : {sig}) -> String {{\n  [{}][x.0]\n}}",
                names.join(", ")
            )));
        } else {
            out.push_str(&block(format!(
                "fn key_{c}(x : {sig}) -> String {{\n  \"{sig}\\{{x.0}}\"\n}}"
            )));
        }
        out.push_str(&block(format!(
            "fn decode_{c}_key(s : String) -> {sig} raise DecodeError {{\n  for x in all_{c}() {{\n    if key_{c}(x) == s {{\n      return x\n    }}\n  }}\n  raise DecodeError(\"not a {sig}: \\{{s}}\")\n}}"
        )));
        out.push_str(&block(format!(
            "fn all_{c}() -> Array[{sig}] {{\n  [{}]\n}}",
            all.join(", ")
        )));
        out.push_str(&atom_codec(sig));
    }
    for (name, members) in &model.enums {
        if name == BOOL {
            continue;
        }
        let c = mbt_codec(name);
        out.push_str(&block(format!(
            "{derive}\npub(all) enum {name} {{\n{}\n}}",
            members
                .iter()
                .map(|m| format!("  {m}"))
                .collect::<Vec<_>>()
                .join("\n")
        )));
        let keys: Vec<String> = members
            .iter()
            .map(|m| format!("    {m} => \"{m}\""))
            .collect();
        out.push_str(&block(format!(
            "fn key_{c}(x : {name}) -> String {{\n  match x {{\n{}\n  }}\n}}",
            keys.join("\n")
        )));
        out.push_str(&block(format!(
            "fn decode_{c}_key(s : String) -> {name} raise DecodeError {{\n  for x in all_{c}() {{\n    if key_{c}(x) == s {{\n      return x\n    }}\n  }}\n  raise DecodeError(\"not a {name}: \\{{s}}\")\n}}"
        )));
        out.push_str(&block(format!(
            "fn all_{c}() -> Array[{name}] {{\n  [{}]\n}}",
            members.join(", ")
        )));
        out.push_str(&atom_codec(name));
    }
    for (name, children) in &model.sums {
        let c = mbt_codec(name);
        out.push_str(&block(format!(
            "/// One of {}.\n{derive}\npub(all) enum {name} {{\n{}\n}}",
            children.join(", "),
            children
                .iter()
                .map(|child| format!("  {child}({child})"))
                .collect::<Vec<_>>()
                .join("\n")
        )));
        let keys: Vec<String> = children
            .iter()
            .map(|child| format!("    {child}(v) => key_{}(v)", mbt_codec(child)))
            .collect();
        out.push_str(&block(format!(
            "fn key_{c}(x : {name}) -> String {{\n  match x {{\n{}\n  }}\n}}",
            keys.join("\n")
        )));
        out.push_str(&block(format!(
            "fn decode_{c}_key(s : String) -> {name} raise DecodeError {{\n  for x in all_{c}() {{\n    if key_{c}(x) == s {{\n      return x\n    }}\n  }}\n  raise DecodeError(\"not a {name}: \\{{s}}\")\n}}"
        )));
        let alls: Vec<String> = children
            .iter()
            .map(|child| {
                format!(
                    "  for x in all_{}() {{\n    all.push({name}::{child}(x))\n  }}",
                    mbt_codec(child)
                )
            })
            .collect();
        out.push_str(&block(format!(
            "fn all_{c}() -> Array[{name}] {{\n  let all : Array[{name}] = []\n{}\n  all\n}}",
            alls.join("\n")
        )));
        out.push_str(&atom_codec(name));
    }
    structured::moonbit(model, &mut out);
    for record in &model.records {
        let derive = if model.has_structures() { "" } else { derive };
        let name = &record.name;
        let c = mbt_codec(name);
        let fields: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| format!("  {field} : {}", mbt_type(sort)))
            .collect();
        out.push_str(&block(format!(
            "/// A record, equal when its fields are.\n{derive}\npub(all) struct {name} {{\n{}\n}}",
            fields.join("\n")
        )));
        let encoded: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| {
                format!("  m[\"{field}\"] = encode_{}(x.{field})", mbt_codec(sort))
            })
            .collect();
        out.push_str(&block(format!(
            "fn encode_{c}(x : {name}) -> Json {{\n  let m : Map[String, Json] = Map([])\n{}\n  Json::object(m)\n}}",
            encoded.join("\n")
        )));
        let names: Vec<String> = record.fields.iter().map(|(f, _)| quote(f)).collect();
        let decoded: Vec<String> = record
            .fields
            .iter()
            .map(|(field, sort)| format!("{field}: decode_{}(m[\"{field}\"])", mbt_codec(sort)))
            .collect();
        let refinement = refinement_test(record, RefinementTarget::MoonBit);
        let value = decoded.join(", ");
        let constructor = if refinement.is_empty() {
            format!("  {{ {value} }}")
        } else {
            format!(
                "  let x : {name} = {{ {value} }}\n  guard {refinement} else {{ raise DecodeError(\"{name}: violates where constraint\") }}\n  x"
            )
        };
        out.push_str(&block(format!(
            "fn decode_{c}(v : Json) -> {name} raise DecodeError {{\n  let m = fields(v, [{}])\n{constructor}\n}}",
            names.join(", ")
        )));
    }
    for var in [false, true] {
        let name = if var { "State" } else { "Config" };
        let lower = name.to_lowercase();
        let relations: Vec<_> = model.relations.iter().filter(|r| r.var == var).collect();
        let fields: Vec<String> = relations
            .iter()
            .map(|r| format!("  {} : {}", r.name, mbt_relation(&r.shape)))
            .collect();
        out.push_str(&block(format!(
            "/// The model's {}.\npub(all) struct {name} {{\n{}\n}}",
            if var {
                "state (vars)"
            } else {
                "configuration (rels)"
            },
            fields.join("\n")
        )));
        let mut encode = Vec::new();
        let mut decode = Vec::new();
        for relation in &relations {
            let field = &relation.name;
            let (sort, mult) = target(&relation.shape);
            let c = mbt_codec(sort);
            let encode_held = |value: &str| match mult {
                Mult::Set | Mult::Some => {
                    format!("Json::array([for e in {value} => encode_{c}(e)])")
                }
                Mult::Lone => format!(
                    "match {value} {{\n    Some(e) => encode_{c}(e)\n    None => Json::null()\n  }}"
                ),
                Mult::One => format!("encode_{c}({value})"),
            };
            let decode_held = |value: &str| match mult {
                Mult::Set | Mult::Some => format!(
                    "{{\n    let set : Set[{t}] = Set([])\n    for item in items({value}) {{\n      set.insert(decode_{c}(item))\n    }}\n    set\n  }}",
                    t = mbt_type(sort)
                ),
                Mult::Lone => format!(
                    "match {value} {{\n    Null => None\n    other => Some(decode_{c}(other))\n  }}"
                ),
                Mult::One => format!("decode_{c}({value})"),
            };
            match &relation.shape {
                Shape::Unary { .. } => {
                    encode.push(format!(
                        "  m[\"{field}\"] = {}",
                        encode_held(&format!("x.{field}"))
                    ));
                    decode.push(format!(
                        "  let {field} = {}",
                        decode_held(&format!("m[\"{field}\"]"))
                    ));
                }
                Shape::Binary { from: domain, .. } => {
                    let d = mbt_codec(domain);
                    let missing = match mult {
                        Mult::Set | Mult::Some => "Json::array([])",
                        _ => "Json::null()",
                    };
                    let present = match mult {
                        Mult::Set | Mult::Some => {
                            format!("Json::array([for e in v => encode_{c}(e)])")
                        }
                        _ => format!("encode_{c}(v)"),
                    };
                    encode.push(format!(
                        "  let {field} : Map[String, Json] = Map([])\n  for k in all_{d}() {{\n    {field}[key_{d}(k)] = match x.{field}.get(k) {{\n      Some(v) => {present}\n      None => {missing}\n    }}\n  }}\n  m[\"{field}\"] = Json::object({field})"
                    ));
                    let value_type = match mult {
                        Mult::Lone | Mult::One => mbt_type(sort),
                        _ => format!("Set[{}]", mbt_type(sort)),
                    };
                    let insert = match mult {
                        Mult::Lone => format!(
                            "match raw {{\n      Null => ()\n      other => {field}[k] = decode_{c}(other)\n    }}"
                        ),
                        Mult::One => format!("{field}[k] = decode_{c}(raw)"),
                        _ => format!(
                            "let set : Set[{t}] = Set([])\n    for item in items(raw) {{\n      set.insert(decode_{c}(item))\n    }}\n    {field}[k] = set",
                            t = mbt_type(sort)
                        ),
                    };
                    decode.push(format!(
                        "  let entries = fields(m[\"{field}\"], [for k in all_{d}() => key_{d}(k)])\n  let {field} : Map[{}, {value_type}] = Map([])\n  for k in all_{d}() {{\n    let raw = entries[key_{d}(k)]\n    {insert}\n  }}",
                        mbt_type(domain)
                    ));
                }
            }
        }
        let names: Vec<String> = relations.iter().map(|r| quote(&r.name)).collect();
        let built: Vec<String> = relations.iter().map(|r| r.name.clone()).collect();
        out.push_str(&block(format!(
            "/// Writes the JSON form shared with the other bindings.\npub fn encode_{lower}(x : {name}) -> Json {{\n  let m : Map[String, Json] = Map([])\n{}\n  Json::object(m)\n}}",
            encode.join("\n")
        )));
        let constructed = if built.is_empty() {
            format!("{name}::{{  }}")
        } else {
            format!("{name}::{{ {} }}", built.join(", "))
        };
        out.push_str(&block(format!(
            "/// Reads the JSON form, rejecting unknown and missing fields.\npub fn decode_{lower}(v : Json) -> {name} raise DecodeError {{\n  let m = fields(v, [{}])\n{}\n  {constructed}\n}}",
            names.join(", "),
            decode.join("\n")
        )));
    }
    // Commands, the trait and the server.
    let variants: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            if action.params.is_empty() {
                format!("  {}", capital(&action.name))
            } else {
                let params: Vec<String> = action
                    .params
                    .iter()
                    .map(|(param, sort)| format!("{param}~ : {}", mbt_type(sort)))
                    .collect();
                format!("  {}({})", capital(&action.name), params.join(", "))
            }
        })
        .collect();
    out.push_str(&block(format!(
        "/// One action with its arguments.\n#derive(Eq, Debug)\npub(all) enum Command {{\n{}\n}}",
        variants.join("\n")
    )));
    let cases: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let mut names = vec![quote("kind")];
            names.extend(
                action
                    .params
                    .iter()
                    .map(|(p, _)| quote(command_argument_key(p))),
            );
            let args: Vec<String> = action
                .params
                .iter()
                .map(|(param, sort)| {
                    let key = command_argument_key(param);
                    format!("{param}=decode_{}(m[\"{key}\"])", mbt_codec(sort))
                })
                .collect();
            let make = if args.is_empty() {
                capital(&action.name)
            } else {
                format!("{}({})", capital(&action.name), args.join(", "))
            };
            format!(
                "    \"{}\" => {{\n      let m = fields(v, [{}])\n      {make}\n    }}",
                action.name,
                names.join(", ")
            )
        })
        .collect();
    out.push_str(&block(format!(
        "/// Reads `{{\"kind\": action, param: value}}`.\npub fn decode_command(v : Json) -> Command raise DecodeError {{\n  guard v is Object(o) && o.get(\"kind\") is Some(String(kind)) else {{\n    raise DecodeError(\"no kind: \\{{v.stringify()}}\")\n  }}\n  match kind {{\n{}\n    other => raise DecodeError(\"no action \\{{other}}\")\n  }}\n}}",
        cases.join("\n")
    )));
    let model_name = &model.name;
    let methods: Vec<String> = model
        .actions
        .iter()
        .map(|action| {
            let mut params = vec!["Self".to_owned()];
            params.extend(action.params.iter().map(|(_, sort)| mbt_type(sort)));
            let notes: String = domain_notes(action)
                .iter()
                .map(|note| format!("\n  /// {note}"))
                .collect();
            if let Some(result) = &action.result {
                return format!(
                    "  /// Applies `{0}` when its guards hold and returns `{1}`, or `None`.{notes}\n  fn {0}({2}) -> Option[{3}]",
                    action.name,
                    result.name,
                    params.join(", "),
                    mbt_relation(&result.shape)
                );
            }
            format!(
                "  /// Applies `{0}` when its guards hold, and says whether it did.{notes}\n  fn {0}({1}) -> Bool",
                action.name,
                params.join(", ")
            )
        })
        .collect();
    out.push_str(&block(format!(
        "/// The model {model_name}: an implementation keeps the state and applies the actions.\npub(open) trait {model_name} {{\n  fn state(Self) -> State\n{}\n}}",
        methods.join("\n")
    )));
    // Each command's pattern and its call.
    let calls: Vec<(&Action, String, String)> = model
        .actions
        .iter()
        .map(|action| {
            let params: Vec<&str> = action.params.iter().map(|(p, _)| p.as_str()).collect();
            let (pattern, call) = if params.is_empty() {
                (
                    capital(&action.name),
                    format!("{model_name}::{}(domain)", action.name),
                )
            } else {
                let pattern: Vec<String> = params.iter().map(|p| format!("{p}~")).collect();
                (
                    format!("{}({})", capital(&action.name), pattern.join(", ")),
                    format!(
                        "{model_name}::{}(domain, {})",
                        action.name,
                        params.join(", ")
                    ),
                )
            };
            (action, pattern, call)
        })
        .collect();
    let applies: Vec<String> = calls
        .iter()
        .map(|(action, pattern, call)| match returned(action) {
            None => format!("    {pattern} => {call}"),
            Some(_) => format!("    {pattern} => {call} is Some(_)"),
        })
        .collect();
    let apply_param = if applies.is_empty() {
        "D".to_owned()
    } else {
        format!("D : {model_name}")
    };
    out.push_str(&block(format!(
        "/// Runs a command on an implementation.\npub fn[{apply_param}] apply(domain : D, command : Command) -> Bool {{\n  match command {{\n{}\n  }}\n}}",
        applies.join("\n")
    )));
    let results = has_results(model);
    if results {
        let answers: Vec<String> = calls
            .iter()
            .map(|(action, pattern, call)| {
                let Some((sort, mult)) = returned(action) else {
                    return format!("    {pattern} => reply[\"accepted\"] = Json::boolean({call})");
                };
                let c = mbt_codec(sort);
                let result = match mult {
                    Mult::Set | Mult::Some => {
                        format!("Json::array([for e in result => encode_{c}(e)])")
                    }
                    Mult::Lone => format!(
                        "match result {{\n            Some(e) => encode_{c}(e)\n            None => Json::null()\n          }}"
                    ),
                    Mult::One => format!("encode_{c}(result)"),
                };
                format!(
                    "    {pattern} =>\n      match {call} {{\n        Some(result) => {{\n          reply[\"accepted\"] = Json::boolean(true)\n          reply[\"result\"] = {result}\n        }}\n        None => reply[\"accepted\"] = Json::boolean(false)\n      }}"
                )
            })
            .collect();
        out.push_str(&block(format!(
            "/// Runs a command on an implementation and writes its reply without the\n/// state: whether it was accepted, and what an accepted action returns.\nfn[D : {model_name}] answer(\n  domain : D,\n  command : Command,\n  reply : Map[String, Json],\n) -> Unit {{\n  match command {{\n{}\n  }}\n}}",
            answers.join("\n")
        )));
    }
    let (shown, run) = if results {
        (
            "with `{\"accepted\":..,\"state\":..}`,\n/// and `\"result\":..` where the action returns one",
            "answer(domain, decode_command(command), reply)",
        )
    } else {
        (
            "with `{\"accepted\":..,\"state\":..}`",
            "reply[\"accepted\"] = Json::boolean(apply(domain, decode_command(command)))",
        )
    };
    out.push_str(&block(
        "/// One driver of idealis-check's JSON Lines protocol.\npub struct Server[D] {\n  create : (Config) -> D\n  mut domain : D?\n}".into(),
    ));
    out.push_str(&block(
        "/// A server that builds an implementation from each configuration.\npub fn[D] Server::Server(create : (Config) -> D) -> Server[D] {\n  { create, domain: None }\n}".into(),
    ));
    out.push_str(&format!(
        "///|\n/// Answers one line: `{{\"op\":\"reset\",\"config\":..}}` with `{{\"state\":..}}`, and\n/// `{{\"op\":\"apply\",\"command\":..}}` {shown}.\n\
         pub fn[D : {model_name}] Server::handle(self : Server[D], line : String) -> String {{\n  let reply : Map[String, Json] = Map([])\n  try {{\n    let message = @json.parse(line)\n    guard message is Object(o) && o.get(\"op\") is Some(String(op)) else {{\n      raise DecodeError(\"no op\")\n    }}\n    match (op, self.domain) {{\n      (\"reset\", _) => {{\n        guard o.get(\"config\") is Some(config) else {{ raise DecodeError(\"no config\") }}\n        let domain = (self.create)(decode_config(config))\n        self.domain = Some(domain)\n        reply[\"state\"] = encode_state({model_name}::state(domain))\n      }}\n      (\"apply\", Some(domain)) => {{\n        guard o.get(\"command\") is Some(command) else {{\n          raise DecodeError(\"no command\")\n        }}\n        {run}\n        reply[\"state\"] = encode_state({model_name}::state(domain))\n      }}\n      _ => raise DecodeError(\"unexpected message: \\{{line}}\")\n    }}\n  }} catch {{\n    e => reply[\"error\"] = Json::string(e.to_string())\n  }}\n  Json::object(reply).stringify()\n}}\n"
    ));
    out
}
