use super::{Id, array, id, is_integer, name, string};
use crate::{Error, Result, string_literal, unsupported};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy)]
pub(super) struct Literal<'ir>(&'ir Value);

impl Literal<'_> {
    pub(super) fn expression(self, occurrence: Id) -> Value {
        let mut literal = self.0.clone();
        literal["id"] = json!(occurrence);
        literal
    }
}

fn scalar_literal(value: &Value) -> Result<&str> {
    if value.as_object().is_none_or(|fields| fields.len() != 3) {
        return unsupported("instance override must be a closed literal");
    }
    match string(value, "kind")? {
        "int" if is_integer(&value["value"]) => Ok("int"),
        "bool" if value["value"].is_boolean() => Ok("bool"),
        "str" if value["value"].is_string() => {
            string_literal::encode(string(value, "value")?, "instance string override")?;
            Ok("str")
        }
        _ => unsupported("instance override must be a closed literal"),
    }
}

fn scalar_type(annotation: &Value) -> Result<&str> {
    id(annotation)?;
    match string(annotation, "kind")? {
        kind @ ("int" | "str" | "bool") if annotation.as_object().is_some_and(|t| t.len() == 2) => {
            Ok(kind)
        }
        _ => unsupported("instance override type mismatch"),
    }
}

pub(super) enum InstanceTarget<'ir> {
    Declaration(Id),
    Literal(Literal<'ir>),
}

pub(super) struct Instance<'ir> {
    pub(super) owner: Id,
    pub(super) prototype: Id,
    pub(super) declaration: &'ir Value,
    owner_name: &'ir str,
    prototype_name: &'ir str,
    members: BTreeMap<Id, &'ir Value>,
    literals: BTreeMap<Id, Literal<'ir>>,
}

impl<'ir> Instance<'ir> {
    pub(super) fn read(
        modules: &'ir [Value],
        main: Id,
        table: &Map<String, Value>,
    ) -> Result<Option<Self>> {
        let (owner_index, owner) = modules
            .iter()
            .enumerate()
            .find(|(_, module)| module["id"].as_u64() == Some(main))
            .ok_or_else(|| Error("instance owner not in the IR".into()))?;
        let mut instances = array(owner, "declarations")?
            .iter()
            .filter(|declaration| declaration["kind"] == "instance");
        let Some(declaration) = instances.next() else {
            return Ok(None);
        };
        if instances.next().is_some() {
            return unsupported("multiple module instances");
        }
        if declaration["identityOverride"] != true
            || declaration.get("qualifiedName").is_some()
            || declaration.get("defName").is_some()
        {
            return unsupported("instance identity mode other than .*");
        }
        if declaration
            .get("fromSource")
            .is_some_and(|source| !source.is_string())
        {
            return Err(Error("invalid instance fromSource".into()));
        }
        let prototype_name = name(declaration, "protoName")?;
        let prototype = modules[..owner_index]
            .iter()
            .find(|module| module["name"] == prototype_name)
            .ok_or_else(|| Error("instance prototype not found before the owner".into()))?;

        let mut members = BTreeMap::new();
        let mut names = BTreeSet::new();
        let mut const_count = 0;
        for member in array(prototype, "declarations")? {
            let kind = string(member, "kind")?;
            if matches!(kind, "const" | "def" | "var" | "typedef") {
                if members.insert(id(member)?, member).is_some()
                    || !names.insert(name(member, "name")?)
                {
                    return Err(Error("duplicate instance prototype member".into()));
                }
                if kind == "const" {
                    const_count += 1;
                }
            }
        }

        let mut instance = Self {
            owner: main,
            prototype: id(prototype)?,
            declaration,
            owner_name: name(owner, "name")?,
            prototype_name,
            members,
            literals: BTreeMap::new(),
        };
        let mut occurrences = BTreeSet::from([id(declaration)?]);
        let mut override_names = BTreeSet::new();
        for pair in array(declaration, "overrides")? {
            let Some([parameter, expression]) = pair.as_array().map(Vec::as_slice) else {
                return Err(Error("malformed instance override".into()));
            };
            let spelling = name(parameter, "name")?;
            let key = id(parameter)?;
            let occurrence = id(expression)?;
            if !override_names.insert(spelling) {
                return unsupported(format!("duplicate instance override {spelling}"));
            }
            if !occurrences.insert(key)
                || !occurrences.insert(occurrence)
                || instance.members.contains_key(&key)
                || instance.members.contains_key(&occurrence)
                || table.contains_key(&occurrence.to_string())
            {
                return Err(Error("inconsistent instance override ids".into()));
            }
            let row = table
                .get(&key.to_string())
                .ok_or_else(|| inconsistent(spelling))?;
            let member = instance.imported_member(main, row, spelling)?;
            if member["kind"] != "const" {
                return Err(inconsistent(spelling));
            }
            let annotation = &member["typeAnnotation"];
            if expression["kind"] == "app" && expression["opcode"] == "Set" {
                if expression.as_object().is_none_or(|obj| obj.len() != 4) {
                    return unsupported("instance override must be a closed literal");
                }
                if annotation["kind"] != "set"
                    || annotation.as_object().is_none_or(|obj| obj.len() != 3)
                {
                    return unsupported(format!("instance override type mismatch for {spelling}"));
                }
                id(annotation)?;
                let elem = &annotation["elem"];
                let element = if elem["kind"] == "const" {
                    let bad = || Error(format!("inconsistent element alias for {spelling}"));
                    let row = table.get(&id(elem)?.to_string()).ok_or_else(bad)?;
                    let target = instance.members.get(&id(row)?).ok_or_else(bad)?;
                    if elem.as_object().is_none_or(|obj| obj.len() != 3)
                        || row != *target
                        || row["kind"] != "typedef"
                        || row["name"] != elem["name"]
                        || row.get("hidden").is_some()
                        || row["depth"] != 0
                        || row.get("importedFrom").is_some()
                        || row.get("namespaces").is_some()
                    {
                        return Err(bad());
                    }
                    scalar_type(&row["type"])?
                } else {
                    scalar_type(elem)?
                };
                for arg in array(expression, "args")? {
                    let node = id(arg)?;
                    if !occurrences.insert(node)
                        || instance.members.contains_key(&node)
                        || table.contains_key(&node.to_string())
                    {
                        return Err(Error("inconsistent instance override ids".into()));
                    }
                    if scalar_literal(arg)? != element {
                        return unsupported(format!(
                            "instance override type mismatch for {spelling}"
                        ));
                    }
                }
            } else if scalar_literal(expression)? != scalar_type(annotation)? {
                return unsupported(format!("instance override type mismatch for {spelling}"));
            }
            instance.literals.insert(id(member)?, Literal(expression));
        }
        if instance.literals.len() != const_count {
            return unsupported("incomplete instance overrides");
        }
        Ok(Some(instance))
    }

    pub(super) fn check_coexisting_import(&self, source: Id, alias: Option<&str>) -> Result<()> {
        if source == self.prototype || alias == Some(self.prototype_name) {
            return unsupported("another import or export of the instance prototype");
        }
        Ok(())
    }

    pub(super) fn supplies(&self, module: Id, declaration: Id) -> bool {
        module == self.prototype && self.literals.contains_key(&declaration)
    }

    pub(super) fn imported_target(
        &self,
        owner: Id,
        row: &Value,
        spelling: &str,
    ) -> Result<InstanceTarget<'ir>> {
        let member = self.imported_member(owner, row, spelling)?;
        let member_id = id(member)?;
        Ok(match self.literals.get(&member_id) {
            Some(&literal) => InstanceTarget::Literal(literal),
            None => InstanceTarget::Declaration(member_id),
        })
    }

    pub(super) fn prototype_literal(
        &self,
        module: Id,
        row: &Value,
        spelling: &str,
    ) -> Result<Literal<'ir>> {
        if module != self.prototype
            || row.get("importedFrom").is_some()
            || row.get("hidden").is_some()
            || row
                .get("namespaces")
                .is_some_and(|path| !path.as_array().is_some_and(Vec::is_empty))
        {
            return Err(inconsistent(spelling));
        }
        let member = self.member(row, spelling)?;
        self.literals
            .get(&id(member)?)
            .copied()
            .ok_or_else(|| inconsistent(spelling))
    }

    fn imported_member(&self, owner: Id, row: &Value, spelling: &str) -> Result<&'ir Value> {
        let path = row["namespaces"].as_array().map(Vec::as_slice);
        if owner != self.owner
            || row.get("importedFrom") != Some(self.declaration)
            || row["hidden"] != true
            || !matches!(path, Some([prototype, owner])
                if prototype.as_str() == Some(self.prototype_name)
                    && owner.as_str() == Some(self.owner_name))
        {
            return Err(inconsistent(spelling));
        }
        self.member(row, spelling)
    }

    fn member(&self, row: &Value, spelling: &str) -> Result<&'ir Value> {
        let member = self
            .members
            .get(&id(row)?)
            .copied()
            .ok_or_else(|| inconsistent(spelling))?;
        if row["depth"].as_u64() != Some(0)
            || row["name"] != spelling
            || member["name"] != spelling
            || row["kind"] != member["kind"]
            || row.get("qualifier") != member.get("qualifier")
            || (matches!(member["kind"].as_str(), Some("const" | "var"))
                && row.get("typeAnnotation") != member.get("typeAnnotation"))
            || (member["kind"] == "typedef" && row.get("type") != member.get("type"))
        {
            return Err(inconsistent(spelling));
        }
        Ok(member)
    }
}

fn inconsistent(spelling: &str) -> Error {
    Error(format!("inconsistent instance binding for {spelling}"))
}

#[cfg(test)]
mod tests {
    use super::{Instance, InstanceTarget, id};
    use crate::{Options, Translation, translate, translate_entry};
    use serde_json::{Value, json};

    const POSITIVE: &str = include_str!("../tests/fixtures/entry_instances/Positive.json");
    const FROM_SOURCE: &str = include_str!("../tests/fixtures/entry_instances/FromSource.json");
    const UNUSED_STATE: &str = include_str!("../tests/fixtures/entry_instances/UnusedState.json");
    const REFUSALS: &str = include_str!("../tests/fixtures/entry_instances/refusals.json");

    fn options(invariant: &str) -> Options {
        Options {
            invariants: vec![invariant.into()],
            ..Options::default()
        }
    }

    fn check(out: Translation) -> (String, usize) {
        let outcome = idealis_core::compile_tla_with_options(
            &out.source,
            &out.config,
            idealis_core::CompileOptions {
                irVersion: idealis_core::IrVersion::V2,
            },
        )
        .unwrap()
        .check(idealis_core::SafetyBounds {
            max_depth: 8,
            max_states: 16,
            max_work: 100_000,
            max_temporal_nodes: None,
        })
        .unwrap();
        (outcome.status, outcome.states)
    }

    fn refusal(bundle: &Value, options: &Options, expected: &str) {
        let error = translate_entry(&bundle.to_string(), options).unwrap_err().0;
        assert!(error.contains(expected), "{error}");
    }

    fn declaration<'a>(module: &'a Value, name: &str) -> &'a Value {
        module["declarations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|declaration| declaration["name"] == name)
            .unwrap()
    }

    #[test]
    fn literals_reach_prototype_bodies_caller_and_dependency_arguments() {
        for step in ["step", "direct"] {
            let selected = Options {
                step: step.into(),
                ..options("safe")
            };
            let out = translate_entry(POSITIVE, &selected).unwrap();
            let state = out
                .source
                .lines()
                .find(|line| line.starts_with("VARIABLES "))
                .unwrap();
            assert!(state.ends_with("slot") && !state.contains(','), "{state}");
            assert_eq!(check(out), ("complete".into(), 2));
        }
        assert_eq!(
            check(translate_entry(POSITIVE, &options("broken")).unwrap()),
            ("invariant-violation".into(), 2)
        );
    }

    #[test]
    fn source_import_and_unqualified_command_roots_keep_instance_state() {
        let selected = Options {
            init: "setup".into(),
            step: "update".into(),
            ..options("safe")
        };
        assert_eq!(
            check(translate_entry(FROM_SOURCE, &selected).unwrap()),
            ("complete".into(), 1)
        );
        let qualified = Options {
            init: "Base::setup".into(),
            ..selected
        };
        let error = translate_entry(FROM_SOURCE, &qualified).unwrap_err().0;
        assert!(error.contains("Base::setup not found"), "{error}");
    }

    #[test]
    fn omitted_instance_cannot_hide_state() {
        let error = translate_entry(UNUSED_STATE, &Options::default())
            .unwrap_err()
            .0;
        assert!(
            error.contains("omitted import of stateful module"),
            "{error}"
        );
        let error = translate_entry(UNUSED_STATE, &options("safe"))
            .unwrap_err()
            .0;
        assert!(
            error.contains("refers to 0 of 1 declared variables"),
            "{error}"
        );
    }

    #[test]
    fn rejects_unsupported_official_fragments() {
        let bundles: Value = serde_json::from_str(REFUSALS).unwrap();
        for (case, expected) in [
            ("Aliased", "instance identity mode"),
            ("Multiple", "multiple module instances"),
            (
                "Coexists",
                "another import or export of the instance prototype",
            ),
            ("Incomplete", "incomplete instance overrides"),
            ("Duplicate", "duplicate instance override"),
            ("Nonliteral", "instance override must be a closed literal"),
        ] {
            assert_eq!(bundles[case]["errors"], json!([]), "{case}");
            refusal(&bundles[case], &Options::default(), expected);
        }
    }

    #[test]
    fn rejects_tampered_override_values_and_key_bindings() {
        let official: Value = serde_json::from_str(FROM_SOURCE).unwrap();
        let key = official["modules"][1]["declarations"][0]["overrides"][0][0]["id"].to_string();
        let mut bundle = official.clone();
        bundle["modules"][1]["declarations"][0]["overrides"][0][1]["kind"] = json!("bool");
        bundle["modules"][1]["declarations"][0]["overrides"][0][1]["value"] = json!(true);
        bundle["table"][&key]["importedFrom"] = bundle["modules"][1]["declarations"][0].clone();
        refusal(&bundle, &options("safe"), "instance override type mismatch");

        let mut bundle = official.clone();
        bundle["table"][&key]["id"] = json!(9999);
        refusal(&bundle, &options("safe"), "inconsistent instance binding");

        let mut bundle = official.clone();
        bundle["table"][&key]["importedFrom"]["fromSource"] = json!("./Other");
        refusal(&bundle, &options("safe"), "inconsistent instance binding");
    }

    #[test]
    fn rejects_tampered_caller_and_prototype_provenance() {
        let official: Value = serde_json::from_str(POSITIVE).unwrap();
        let main = &official["modules"][2];
        let direct = declaration(main, "direct");
        let operator = direct["expr"]["args"][1]["id"].to_string();
        let update = declaration(&official["modules"][1], "update");
        let flag = update["expr"]["args"][1]["args"][0]["id"].to_string();

        let mut bundle = official.clone();
        bundle["table"][&operator]["namespaces"] = json!(["Proto"]);
        let direct_step = Options {
            step: "direct".into(),
            ..options("safe")
        };
        refusal(&bundle, &direct_step, "inconsistent instance binding");

        let mut bundle = official.clone();
        bundle["table"][&flag]["importedFrom"] = main["declarations"][0].clone();
        bundle["table"][&flag]["namespaces"] = json!(["Proto", "Positive"]);
        bundle["table"][&flag]["hidden"] = json!(true);
        refusal(&bundle, &options("safe"), "inconsistent instance binding");

        let mut bundle = official.clone();
        let step = declaration(main, "step")["expr"]["id"].to_string();
        bundle["table"][&step]["importedFrom"]["id"] = json!(9999);
        refusal(&bundle, &options("safe"), "inconsistent instance binding");

        let mut bundle = official.clone();
        let helper = &mut bundle["modules"][0]["declarations"][0]["expr"]["expr"]["args"][0];
        let occurrence = helper["id"].to_string();
        helper["name"] = json!("flag");
        bundle["table"][&occurrence] = official["table"][&flag].clone();
        refusal(&bundle, &options("safe"), "inconsistent Quint binding");
    }

    #[test]
    fn string_overrides_must_emit_a_valid_tla_literal() {
        let mut bundle: Value = serde_json::from_str(POSITIVE).unwrap();
        let edge = &mut bundle["modules"][2]["declarations"][0];
        edge["overrides"][2][1]["value"] = json!("ready\u{200b}");
        let edge = edge.clone();
        for row in bundle["table"].as_object_mut().unwrap().values_mut() {
            if row["importedFrom"]["id"] == edge["id"] {
                row["importedFrom"] = edge.clone();
            }
        }
        refusal(
            &bundle,
            &options("safe"),
            "cannot be emitted as a TLA+ literal",
        );
    }

    #[test]
    fn imported_type_occurrences_use_their_own_provenance() {
        let bundle: Value = serde_json::from_str(POSITIVE).unwrap();
        let modules = bundle["modules"].as_array().unwrap();
        let prototype = &modules[1];
        let main = &modules[2];
        let main_id = id(main).unwrap();
        let table = bundle["table"].as_object().unwrap();
        let instance = Instance::read(modules, main_id, table).unwrap().unwrap();
        let alias = declaration(prototype, "Choice");
        let local_type = &declaration(prototype, "slot")["typeAnnotation"];
        let local_row = &table[&id(local_type).unwrap().to_string()];
        let imported_type = &declaration(main, "annotated")["typeAnnotation"];
        let imported_row = &table[&id(imported_type).unwrap().to_string()];
        assert_eq!(local_row["id"], imported_row["id"]);
        assert!(matches!(
            instance.imported_target(main_id, imported_row, "Choice").unwrap(),
            InstanceTarget::Declaration(member) if member == id(alias).unwrap()
        ));
        for row in [local_row, imported_row] {
            assert!(
                instance
                    .imported_target(id(prototype).unwrap(), row, "Choice")
                    .is_err()
            );
            assert!(
                instance
                    .prototype_literal(id(prototype).unwrap(), row, "Choice")
                    .is_err()
            );
        }
        assert!(
            instance
                .imported_target(main_id, local_row, "Choice")
                .is_err()
        );
    }

    #[test]
    fn instance_constants_are_values_only() {
        let official: Value = serde_json::from_str(FROM_SOURCE).unwrap();
        let main = &official["modules"][1];
        let key = main["declarations"][0]["overrides"][0][0]["id"].to_string();
        let mut bundle = official.clone();
        let safe = &mut bundle["modules"][1]["declarations"][1];
        assert_eq!(safe["name"], "safe");
        let operator = id(&safe["expr"]).unwrap().to_string();
        safe["expr"]["opcode"] = json!("bound");
        bundle["table"][&operator] = official["table"][&key].clone();
        refusal(&bundle, &options("safe"), "applied as an operator");

        let mut bundle = official;
        let setup = &mut bundle["modules"][0]["declarations"][2];
        assert_eq!(setup["name"], "setup");
        let key = id(&setup["expr"]["args"][1]).unwrap().to_string();
        let target = &mut setup["expr"]["args"][0];
        let occurrence = id(target).unwrap().to_string();
        target["name"] = json!("bound");
        bundle["table"][&occurrence] = bundle["table"][&key].clone();
        refusal(
            &bundle,
            &options("safe"),
            "assign target bound is not a variable",
        );
    }

    #[test]
    fn flattened_translation_and_entry_without_instances_still_work() {
        let flat = include_str!("../../../fixtures/quint-ir/Counter.json");
        assert_eq!(
            check(translate(flat, &options("safety")).unwrap()),
            ("complete".into(), 4)
        );

        let entry = include_str!("../tests/fixtures/entry.json");
        assert_eq!(
            check(translate_entry(entry, &options("safe")).unwrap()),
            ("complete".into(), 2)
        );
    }
}
