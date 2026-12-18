//! The prototype generator (plan 0168): from a checked model, the evidence
//! layer next to the bindings `idealis_model::bindings::rust` writes.
//!
//! For each action `B` it writes the arguments `args::B`, `Evidence<B>`
//! with no constructor outside the module, a `Policy` method `allow_B` the
//! implementation writes, an `Operations` method `B` that takes the
//! evidence, and `check_B`, which returns `Allowed` only when `allow_B`
//! holds. `Allowed` borrows the implementation exclusively until `commit`
//! turns it into the evidence and applies the operation. The policy is the
//! implementation's own code: nothing here is generated from the guards.

use idealis_model::{BOOL, INT, Model, NAT};

/// The bindings of today's generator, unchanged.
pub fn bindings(source: &str) -> Result<String, String> {
    let model = idealis_model::parse(source).map_err(|e| format!("{e:?}"))?;
    Ok(idealis_model::bindings::rust(&model, source))
}

/// The evidence layer for `source`, whose bindings are the module
/// `bindings` next to it.
pub fn evidence(source: &str, bindings: &str) -> Result<String, String> {
    let model = idealis_model::parse(source).map_err(|e| format!("{e:?}"))?;
    layer(&model, bindings)
}

fn plain(name: &str) -> Result<&str, String> {
    let keyword = matches!(
        name,
        "as" | "break"
            | "const"
            | "continue"
            | "crate"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "Self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "async"
            | "await"
            | "dyn"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "gen"
            | "macro"
            | "override"
            | "priv"
            | "try"
            | "typeof"
            | "unsized"
            | "virtual"
            | "yield"
            | "_"
    );
    if keyword || name.starts_with("__idealis_") {
        return Err(format!(
            "unsupported: the name {name} is renamed in the bindings"
        ));
    }
    Ok(name)
}

fn rust_type(sort: &str) -> Result<String, String> {
    Ok(match sort {
        INT => "i64".into(),
        NAT => "u64".into(),
        BOOL => "bool".into(),
        "Config" | "State" | "Command" | "Driver" | "Value" | "Map" | "BTreeMap" | "BTreeSet" => {
            return Err(format!(
                "unsupported: the sort {sort} is renamed in the bindings"
            ));
        }
        other => format!("model::{}", plain(other)?),
    })
}

fn layer(model: &Model, bindings: &str) -> Result<String, String> {
    let mut args = String::new();
    let mut policy = String::new();
    let mut operations = String::new();
    let mut checks = String::new();
    let mut apply = String::new();
    for action in &model.actions {
        let name = plain(&action.name)?;
        let mut fields = Vec::new();
        let mut names = Vec::new();
        for (param, sort) in &action.params {
            let param = plain(param)?;
            fields.push(format!("pub {param}: {}", rust_type(sort)?));
            names.push(param.to_string());
        }
        let typed: Vec<String> = fields
            .iter()
            .map(|f| f["pub ".len()..].to_string())
            .collect();
        let cloned: Vec<String> = names.iter().map(|n| format!("{n}.clone()")).collect();
        args.push_str(&format!(
            "    #[derive(Clone, Debug, PartialEq, Eq)]\n    pub struct {name} {{ {} }}\n",
            fields.join(", ")
        ));
        let params: String = typed.iter().map(|t| format!(", {t}")).collect();
        policy.push_str(&format!(
            "    /// Whether `{name}` may apply with these arguments.\n    fn allow_{name}(&self{params}) -> bool;\n"
        ));
        operations.push_str(&format!(
            "    /// Applies `{name}`; the evidence says `allow_{name}` held for its arguments.\n    fn {name}(&mut self, evidence: Evidence<args::{name}>);\n"
        ));
        checks.push_str(&format!(
            "/// `Allowed` when `allow_{name}` holds for these arguments.\n\
             pub fn check_{name}<I: Operations>(imp: &mut I{params}) -> Option<Allowed<'_, I, args::{name}>> {{\n\
             \x20   if imp.allow_{name}({}) {{\n\
             \x20       Some(Allowed {{ imp, args: args::{name} {{ {} }} }})\n\
             \x20   }} else {{\n\
             \x20       None\n\
             \x20   }}\n\
             }}\n\
             impl<I: Operations> Allowed<'_, I, args::{name}> {{\n\
             \x20   /// Applies `{name}` with the arguments that were checked.\n\
             \x20   pub fn commit(self) {{\n\
             \x20       let Allowed {{ imp, args }} = self;\n\
             \x20       imp.{name}(Evidence {{ args, _sealed: Sealed }});\n\
             \x20   }}\n\
             }}\n\n",
            cloned.join(", "),
            names.join(", ")
        ));
        apply.push_str(&format!(
            "            model::Command::{name} {{ {0} }} => match check_{name}(domain{1}) {{\n\
             \x20               Some(allowed) => {{\n\
             \x20                   allowed.commit();\n\
             \x20                   true\n\
             \x20               }}\n\
             \x20               None => false,\n\
             \x20           }},\n",
            names.join(", "),
            names.iter().map(|n| format!(", {n}")).collect::<String>()
        ));
    }
    Ok(format!(
        "//! Generated by the plan 0168 prototype from the model {model_name}. Do not edit.\n\
         //!\n\
         //! An operation applies only through `check_*` and `Allowed::commit`.\n\
         //! `Evidence` has no constructor outside this module, so an operation\n\
         //! needs the policy to hold for the same arguments, and `Allowed` holds\n\
         //! the implementation exclusively from the check until the commit.\n\
         #![allow(dead_code, non_camel_case_types, clippy::all)]\n\
         use super::{bindings} as model;\n\
         use serde_json::Value;\n\n\
         /// The arguments of each operation.\n\
         pub mod args {{\n\
         \x20   use super::model;\n\
         {args}}}\n\n\
         /// The policy held for `args`. Only this module makes one.\n\
         pub struct Evidence<B> {{\n\
         \x20   args: B,\n\
         \x20   _sealed: Sealed,\n\
         }}\n\
         struct Sealed;\n\
         impl<B> Evidence<B> {{\n\
         \x20   pub fn args(&self) -> &B {{\n\
         \x20       &self.args\n\
         \x20   }}\n\
         }}\n\n\
         /// When each operation may apply. The implementation writes it.\n\
         pub trait Policy {{\n\
         {policy}}}\n\n\
         /// The operations of the model {model_name}, each applied with its evidence.\n\
         pub trait Operations: Policy + Sized {{\n\
         \x20   fn new(config: &model::Config) -> Self;\n\
         \x20   fn state(&self) -> model::State;\n\
         {operations}}}\n\n\
         /// The policy held for `args`; holds the implementation until `commit`.\n\
         pub struct Allowed<'a, I, B> {{\n\
         \x20   imp: &'a mut I,\n\
         \x20   args: B,\n\
         }}\n\n\
         {checks}\
         /// Drives an implementation for idealis-check's conformance check,\n\
         /// applying each command through its check and commit.\n\
         pub struct Driver<I>(pub Option<I>);\n\
         impl<I: Operations> idealis_check::conform::Driver for Driver<I> {{\n\
         \x20   fn reset(&mut self, config: &Value) -> Result<Value, String> {{\n\
         \x20       let domain = I::new(&model::Config::from_json(config)?);\n\
         \x20       let state = domain.state().to_json();\n\
         \x20       self.0 = Some(domain);\n\
         \x20       Ok(state)\n\
         \x20   }}\n\
         \x20   fn apply(&mut self, command: &Value) -> Result<(bool, Value), String> {{\n\
         \x20       let domain = self.0.as_mut().ok_or(\"apply before reset\")?;\n\
         \x20       let accepted = match model::Command::from_json(command)? {{\n\
         {apply}\
         \x20       }};\n\
         \x20       Ok((accepted, domain.state().to_json()))\n\
         \x20   }}\n\
         }}\n\n\
         /// Checks an implementation against the model's reference semantics.\n\
         pub fn conformance<I: Operations>(budget: idealis_check::conform::Budget) -> idealis_check::conform::Report {{\n\
         \x20   let model = idealis_model::parse(model::MODEL).expect(\"the generated model parses\");\n\
         \x20   idealis_check::conform::conform(&model, &mut Driver::<I>(None), budget)\n\
         }}\n",
        model_name = model.name,
    ))
}
