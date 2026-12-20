use crate::{Emitter, Result, Value, variant_field};
use std::borrow::Cow;
use std::collections::BTreeSet;

impl Emitter<'_> {
    pub(super) fn set_fold(
        &mut self,
        collection: &Value,
        seed: &Value,
        callback: &Value,
    ) -> Result<String> {
        if let Some(([accumulator, element], body)) = lambda_parts(callback)
            && let (Some(accumulator), Some(element)) = (parameter(accumulator), parameter(element))
            && accumulator != element
            && accumulator != "_"
            && element != "_"
        {
            let parameters = [accumulator, element];
            if self.unshadowed("matchVariant", &parameters)
                && let Some(label) = projection_label(body, accumulator, element)
            {
                return self.projected_fold(collection, seed, callback, label);
            }
            if self.unshadowed("union", &parameters)
                && let Some(rhs) = union_term(body, accumulator, element)
            {
                let collection = self.expression(collection)?;
                let seed = self.expression(seed)?;
                self.fresh += 1;
                let id = self.fresh;
                let operator = format!("q_fold_{id}");
                let bound = format!("q_elem_{id}");
                let (params, _) = self.lambda(callback)?;
                let [(_, omitted), (_, parameter)] = params.as_slice() else {
                    unreachable!();
                };
                let literals = self.fold_name_literals();
                if [
                    omitted.as_str(),
                    bound.as_str(),
                    &format!("q_acc_{id}"),
                    &format!("q_rest_{id}"),
                    &format!("q_pick_{id}"),
                ]
                .iter()
                .any(|name| literals.contains(name))
                {
                    self.fresh = id - 1;
                    let (operator, definition) = self.recursive_fold(true, callback)?;
                    return Ok(format!(
                        "(LET {definition} IN {operator}({seed}, {collection}))"
                    ));
                }
                self.scopes.push((element.to_owned(), parameter.clone()));
                let rhs = self.expression(rhs.as_ref());
                self.scopes.pop();
                let rhs = rhs?;
                return Ok(format!(
                    "(LET {operator}({parameter}) == {rhs} IN \
                     ({seed} \\cup (UNION {{{operator}({bound}) : {bound} \\in {collection}}})))"
                ));
            }
        }
        self.fold(true, collection, seed, callback)
    }

    fn unshadowed(&self, operator: &str, parameters: &[&str]) -> bool {
        !parameters.contains(&operator)
            && !self.scopes.iter().any(|(name, _)| name == operator)
            && !self.globals.contains(operator)
    }

    pub(super) fn fold_name_literals(&self) -> &BTreeSet<&str> {
        self.fold_literals.get_or_init(|| {
            let mut literals = BTreeSet::new();
            for definition in self.definitions.values() {
                collect_generated_name_literals(&definition["expr"], &mut literals);
            }
            literals
        })
    }

    fn fold_binding(&self, stem: &str, id: usize) -> String {
        let literals = self.fold_name_literals();
        for suffix in 0.. {
            let name = format!("q_{stem}_{id}_{suffix}");
            if !literals.contains(name.as_str()) && !self.lowered_globals.contains_key(&name) {
                return name;
            }
        }
        unreachable!()
    }

    fn projected_fold(
        &mut self,
        collection: &Value,
        seed: &Value,
        callback: &Value,
        label: &str,
    ) -> Result<String> {
        let collection = self.expression(collection)?;
        let seed = self.expression(seed)?;
        let id = self.fresh + 1;
        let (fallback, definition) = self.recursive_fold(true, callback)?;
        let source = self.fold_binding("source", id);
        let initial = self.fold_binding("seed", id);
        let candidates = self.fold_binding("candidates", id);
        let variant = self.fold_binding("variant", id);
        let matched = self.fold_binding("matched", id);
        let choice = self.fold_binding("choice", id);
        let (guard, payload) = if self.shared_unit_layout {
            (
                format!("{variant}.tag = {label:?}"),
                format!("{matched}.value"),
            )
        } else {
            let field = variant_field(label);
            (
                format!("{field:?} \\in (DOMAIN {variant})"),
                format!("{matched}.{field}"),
            )
        };
        Ok(format!(
            "(LET {definition}  {initial} == {seed}  {source} == {collection}  \
             {candidates} == {{{payload} : {matched} \\in {{{variant} \\in {source} : {guard}}}}} \
             IN IF {candidates} = {{}} THEN {initial} \
             ELSE IF Cardinality({candidates}) = 1 THEN (CHOOSE {choice} \\in {candidates} : TRUE) \
             ELSE {fallback}({initial}, {source}))"
        ))
    }
}

fn collect_generated_name_literals<'a>(expr: &'a Value, literals: &mut BTreeSet<&'a str>) {
    match expr {
        Value::Object(_) if expr["kind"] == "str" => {
            if let Some(value) = expr["value"].as_str().filter(|value| {
                value.starts_with("q_")
                    || matches!(*value, "Apalache" | "ApaFoldSet" | "ApaFoldSeqLeft")
            }) {
                literals.insert(value);
            }
        }
        Value::Object(fields) => {
            for child in fields.values() {
                collect_generated_name_literals(child, literals);
            }
        }
        Value::Array(elements) => {
            for child in elements {
                collect_generated_name_literals(child, literals);
            }
        }
        _ => {}
    }
}

fn arguments<'a, const N: usize>(expr: &'a Value, opcode: &str) -> Option<&'a [Value; N]> {
    if expr["kind"] != "app" || expr["opcode"] != opcode {
        return None;
    }
    expr["args"].as_array()?.as_slice().try_into().ok()
}

fn lambda_parts<const N: usize>(expr: &Value) -> Option<(&[Value; N], &Value)> {
    if expr["kind"] != "lambda" {
        return None;
    }
    let params = expr["params"].as_array()?.as_slice().try_into().ok()?;
    Some((params, expr.get("expr")?))
}

fn parameter(param: &Value) -> Option<&str> {
    param["name"].as_str().filter(|name| !name.is_empty())
}

fn is_name(expr: &Value, name: &str) -> bool {
    expr["kind"] == "name" && expr["name"] == name
}

fn projection_label<'a>(body: &'a Value, accumulator: &str, element: &str) -> Option<&'a str> {
    let [subject, label, handler, wildcard, default] = arguments(body, "matchVariant")?;
    let ([payload], projection) = lambda_parts(handler)?;
    let ([discard], unchanged) = lambda_parts(default)?;
    let label_text = label["value"].as_str()?;
    let payload = parameter(payload)?;
    let discard = parameter(discard)?;
    (is_name(subject, element)
        && label["kind"] == "str"
        && !label_text.is_empty()
        && label_text != "_"
        && wildcard["kind"] == "str"
        && wildcard["value"] == "_"
        && !["_", accumulator, element].contains(&payload)
        && ![accumulator, element].contains(&discard)
        && is_name(projection, payload)
        && is_name(unchanged, accumulator))
    .then_some(label_text)
}

fn union_term<'a>(body: &'a Value, accumulator: &str, element: &str) -> Option<Cow<'a, Value>> {
    let mut expression = body;
    while expression["kind"] == "let" {
        let definition = &expression["opdef"];
        if definition["kind"] != "def"
            || !matches!(definition["qualifier"].as_str(), Some("val" | "pureval"))
            || [accumulator, element, "union"].contains(&parameter(definition)?)
            || !independent(&definition["expr"], Some(accumulator))
        {
            return None;
        }
        expression = expression.get("expr")?;
    }
    let [lhs, rhs] = arguments(expression, "union")?;
    if !is_name(lhs, accumulator) || !independent(rhs, Some(accumulator)) {
        return None;
    }
    if body["kind"] != "let" {
        return Some(Cow::Borrowed(rhs));
    }
    let mut result = body.clone();
    let mut cursor = &mut result;
    while cursor["kind"] == "let" {
        cursor = cursor.get_mut("expr")?;
    }
    let term = cursor.get_mut("args")?.get_mut(1)?.take();
    *cursor = term;
    Some(Cow::Owned(result))
}

fn independent(expr: &Value, accumulator: Option<&str>) -> bool {
    match expr["kind"].as_str() {
        Some("bool") => expr["value"].is_boolean(),
        Some("int") => {
            expr["value"].is_i64() || expr["value"].is_u64() || expr["value"].is_string()
        }
        Some("str") => expr["value"].is_string(),
        Some("name") => expr["name"]
            .as_str()
            .is_some_and(|name| Some(name) != accumulator),
        Some("app") => {
            expr["opcode"]
                .as_str()
                .is_some_and(|opcode| Some(opcode) != accumulator)
                && expr["args"]
                    .as_array()
                    .is_some_and(|args| args.iter().all(|arg| independent(arg, accumulator)))
        }
        Some("lambda") => {
            let mut parameters = BTreeSet::new();
            expr["params"].as_array().is_some_and(|params| {
                params
                    .iter()
                    .all(|param| parameter(param).is_some_and(|name| parameters.insert(name)))
            }) && independent(
                &expr["expr"],
                accumulator.filter(|name| !parameters.contains(name)),
            )
        }
        Some("let") => {
            let definition = &expr["opdef"];
            let Some(name) = parameter(definition) else {
                return false;
            };
            definition["kind"] == "def"
                && matches!(
                    definition["qualifier"].as_str(),
                    Some("def" | "val" | "puredef" | "pureval" | "action")
                )
                && independent(&definition["expr"], accumulator)
                && independent(&expr["expr"], accumulator.filter(|acc| *acc != name))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::independent;
    use crate::{Emitter, Value};
    use idealis_core::{CompileOptions, IrVersion, SafetyBounds, compile_tla_with_options};
    use serde_json::json;

    fn app<const N: usize>(opcode: &str, args: [Value; N]) -> Value {
        json!({"kind": "app", "opcode": opcode, "args": args.as_slice()})
    }

    fn name(name: &str) -> Value {
        json!({"kind": "name", "name": name})
    }

    fn string(value: &str) -> Value {
        json!({"kind": "str", "value": value})
    }

    fn int(value: i32) -> Value {
        json!({"kind": "int", "value": value})
    }

    fn lambda(params: &[&str], expr: Value) -> Value {
        let params: Vec<_> = params.iter().map(|name| json!({"name": name})).collect();
        json!({"kind": "lambda", "params": params, "expr": expr})
    }

    fn let_in(name: &str, value: Value, body: Value) -> Value {
        json!({"kind": "let", "opdef": {"kind": "def", "qualifier": "pureval", "name": name,
                                      "expr": value}, "expr": body})
    }

    fn projection(subject: Value, handler: Value, default: Value) -> Value {
        app(
            "matchVariant",
            [subject, string("Take"), handler, string("_"), default],
        )
    }

    fn projection_body() -> Value {
        projection(
            name("v"),
            lambda(&["x"], name("x")),
            lambda(&["_"], name("acc")),
        )
    }

    fn select(collection: Value, seed: Value) -> Value {
        app(
            "fold",
            [collection, seed, lambda(&["acc", "v"], projection_body())],
        )
    }

    fn variant(label: &str, payload: Value) -> Value {
        app("variant", [string(label), payload])
    }

    fn render(expr: &Value, shared_unit_layout: bool, globals: &[&str], locals: &[&str]) -> String {
        render_using(
            expr,
            shared_unit_layout,
            globals,
            locals,
            crate::FoldOperators::Standard,
        )
    }

    fn render_using(
        expr: &Value,
        shared_unit_layout: bool,
        globals: &[&str],
        locals: &[&str],
        folds: crate::FoldOperators,
    ) -> String {
        let definition = [("test".to_owned(), json!({"expr": expr}))].into();
        Emitter {
            folds,
            lowered_globals: &globals
                .iter()
                .map(|&name| (crate::identifier(name), name))
                .collect(),
            globals: &globals.iter().map(|name| (*name).to_owned()).collect(),
            definitions: &definition,
            shared_unit_layout,
            scopes: locals
                .iter()
                .map(|name| ((*name).into(), "localOp".into()))
                .collect(),
            fold_literals: Default::default(),
            fresh: 0,
            initial: true,
            initial_helpers: None,
        }
        .expression(expr)
        .unwrap()
    }

    fn check(
        expr: &Value,
        expected: &Value,
        shared_unit_layout: bool,
    ) -> Result<(String, usize), String> {
        let expr = render(expr, shared_unit_layout, &[], &[]);
        let expected = render(expected, shared_unit_layout, &[], &[]);
        check_rendered(expr, expected)
    }

    fn check_rendered(expr: String, expected: String) -> Result<(String, usize), String> {
        let source = format!(
            "---- MODULE FoldShapes ----\nEXTENDS Integers, Sequences, FiniteSets, TLC\n             VARIABLE result\nInit == result = {expr}\nStep == UNCHANGED result\n             Inv == result = {expected}\n====\n"
        );
        let config = "INIT Init\nNEXT Step\nINVARIANT Inv\nCHECK_DEADLOCK FALSE\n";
        let program = compile_tla_with_options(
            &source,
            config,
            CompileOptions {
                irVersion: IrVersion::V2,
            },
        )
        .unwrap_or_else(|error| panic!("{error:?}\n{source}"));
        let result = program
            .check(SafetyBounds {
                max_depth: 10,
                max_states: 10,
                max_work: 100_000,
                max_temporal_nodes: None,
            })
            .map_err(|error| error.message)?;
        Ok((result.status, result.states))
    }

    #[test]
    fn selection_checks_payloads_only_after_the_tag_test() {
        let record = app("Rec", [string("msg"), string("one")]);
        let record_seed = app("Rec", [string("msg"), string("seed")]);
        let string_seed = string("seed");
        let unit = app("Tup", []);
        for (set, seed, expected, shared) in [
            (
                app("Set", []),
                string_seed.clone(),
                string_seed.clone(),
                false,
            ),
            (
                app(
                    "Set",
                    [
                        variant("Skip", string("wrong")),
                        variant("Other", string("decoy")),
                    ],
                ),
                string_seed.clone(),
                string_seed.clone(),
                false,
            ),
            (
                app(
                    "Set",
                    [variant("Skip", int(10)), variant("Take", string("one"))],
                ),
                string_seed,
                string("one"),
                false,
            ),
            (
                app(
                    "Set",
                    [
                        variant("Take", record.clone()),
                        variant("Skip", string("a")),
                        variant("Take", record.clone()),
                        variant("Skip", string("b")),
                    ],
                ),
                record_seed,
                record,
                false,
            ),
            (
                app(
                    "Set",
                    [variant("Take", unit.clone()), variant("Skip", unit.clone())],
                ),
                unit.clone(),
                unit,
                true,
            ),
        ] {
            assert_eq!(
                check(&select(set, seed), &expected, shared),
                Ok(("complete".into(), 1))
            );
        }
    }

    #[test]
    fn ambiguity_still_reaches_the_canonical_fold() {
        let a = variant("Take", string("a"));
        let b = variant("Take", string("b"));
        let skip = variant("Skip", string("decoy"));
        for set in [
            app("Set", [a.clone(), skip.clone(), b.clone()]),
            app("Set", [b, skip, a]),
        ] {
            let expr = select(set, string("seed"));
            assert_eq!(
                render(&expr, false, &[], &[])
                    .matches("LET RECURSIVE")
                    .count(),
                1
            );
            assert_eq!(
                check(&expr, &string("a"), false).unwrap_err(),
                "Unsupported TLA input: CHOOSE order for strings or records requires TLC intern IDs absent from the IR"
            );
        }
    }

    #[test]
    fn near_miss_projections_use_the_generic_fold() {
        let identity = lambda(&["x"], name("x"));
        let default = lambda(&["_"], name("acc"));
        let collection = app("Set", [variant("Take", string("one"))]);
        let mut extra = projection_body();
        extra["args"]
            .as_array_mut()
            .unwrap()
            .splice(3..3, [string("Skip"), identity.clone()]);
        for body in [
            projection(name("acc"), identity.clone(), default.clone()),
            projection(name("v"), lambda(&["x"], name("acc")), default.clone()),
            projection(name("v"), identity.clone(), lambda(&["_"], string("other"))),
            projection(name("v"), lambda(&["v"], name("v")), default),
            projection(name("v"), identity, lambda(&["acc"], name("acc"))),
            extra,
        ] {
            let expr = app(
                "fold",
                [
                    collection.clone(),
                    string("seed"),
                    lambda(&["acc", "v"], body),
                ],
            );
            let output = render(&expr, false, &[], &[]);
            assert!(output.contains("LET RECURSIVE"), "{output}");
            assert!(!output.contains("Cardinality"), "{output}");
        }

        let expr = app(
            "fold",
            [
                collection,
                string("seed"),
                lambda(
                    &["acc", "v"],
                    projection(
                        name("v"),
                        lambda(&["x"], name("acc")),
                        lambda(&["_"], name("acc")),
                    ),
                ),
            ],
        );
        assert_eq!(
            check(&expr, &string("seed"), false),
            Ok(("complete".into(), 1))
        );

        let skip = app("Set", [variant("Skip", string("wrong tag"))]);
        let expr = app(
            "fold",
            [
                skip,
                string("seed"),
                lambda(
                    &["acc", "v"],
                    projection(
                        name("v"),
                        lambda(&["x"], name("x")),
                        lambda(&["_"], string("other")),
                    ),
                ),
            ],
        );
        assert_eq!(
            check(&expr, &string("other"), false),
            Ok(("complete".into(), 1))
        );
    }

    #[test]
    fn each_nested_selection_emits_one_fallback() {
        let inner = select(
            app("Set", [variant("Take", string("inner"))]),
            string("unused"),
        );
        let expr = select(app("Set", [variant("Take", inner.clone())]), inner);
        let output = render(&expr, false, &[], &[]);
        assert_eq!(output.matches("LET RECURSIVE").count(), 3);
        assert_eq!(output.matches("Cardinality").count(), 3);
        assert_eq!(
            check(&expr, &string("inner"), false),
            Ok(("complete".into(), 1))
        );
    }

    fn local_fold(collection: Value, body: Value) -> Value {
        app(
            "fold",
            [
                collection,
                app("Set", [int(9)]),
                lambda(&["acc", "e"], body),
            ],
        )
    }

    #[test]
    fn local_union_keeps_bindings_in_scope_and_includes_the_seed() {
        let item = |n| app("Rec", [string("value"), int(n)]);
        let mut body = let_in(
            "n",
            app("field", [name("e"), string("value")]),
            let_in(
                "items",
                app("Set", [name("n"), int(1)]),
                app("union", [name("acc"), name("items")]),
            ),
        );
        body["opdef"]["qualifier"] = json!("val");
        for (collection, expected) in [
            (app("Set", []), app("Set", [int(9)])),
            (
                app("Set", [item(2), item(3)]),
                app("Set", [int(1), int(2), int(3), int(9)]),
            ),
        ] {
            let expr = local_fold(collection, body.clone());
            for mode in [
                crate::FoldOperators::Standard,
                crate::FoldOperators::Apalache,
            ] {
                let output = render_using(&expr, false, &[], &[], mode);
                assert!(output.contains("UNION {"), "missing local union: {output}");
                assert!(!output.contains("ApaFoldSet(") && !output.contains("RECURSIVE"));
                assert_eq!(
                    check_rendered(output.clone(), render(&expected, false, &[], &[])),
                    Ok(("complete".into(), 1))
                );
                assert_eq!(
                    check_rendered(output, render(&app("Set", []), false, &[], &[])),
                    Ok(("invariant-violation".into(), 1))
                );
            }
        }
    }

    #[test]
    fn local_union_keeps_order_for_dependent_or_shadowed_values() {
        let union = app("union", [name("acc"), app("Set", [name("e")])]);
        let mut action = let_in("q", name("e"), union.clone());
        action["opdef"]["qualifier"] = json!("action");
        for body in [
            let_in(
                "n",
                app("size", [name("acc")]),
                app("union", [name("acc"), app("Set", [name("n")])]),
            ),
            let_in("n", name("e"), app("union", [name("acc"), name("acc")])),
            let_in(
                "n",
                app("Set", [name("e")]),
                app("union", [name("n"), app("Set", [int(1)])]),
            ),
            let_in(
                "outer",
                name("e"),
                let_in("inner", name("acc"), union.clone()),
            ),
            let_in("acc", app("Set", []), union.clone()),
            let_in("e", int(1), union.clone()),
            let_in("union", lambda(&["a", "b"], name("a")), union),
            action,
        ] {
            let expr = local_fold(app("Set", [int(1), int(2)]), body);
            let recursive = render(&expr, false, &[], &[]);
            assert!(recursive.contains("LET RECURSIVE"), "{recursive}");
            let native = render_using(&expr, false, &[], &[], crate::FoldOperators::Apalache);
            assert!(
                native.contains("ApaFoldSet(") && !native.contains("UNION {"),
                "{native}"
            );
        }
    }

    #[test]
    fn local_union_respects_generated_name_literals() {
        let body = let_in(
            "local",
            app("size", [app("Set", [string("q_acc_2")])]),
            app("union", [name("acc"), app("Set", [name("local")])]),
        );
        let expr = local_fold(app("Set", [int(1)]), body);
        let output = render(&expr, false, &[], &[]);
        assert!(
            output.contains("LET RECURSIVE q_fold_1") && !output.contains("UNION {"),
            "{output}"
        );
    }

    fn union_fold(collection: Value, seed: Value, rhs: Value, opcode: &str) -> Value {
        app(
            opcode,
            [
                collection,
                seed,
                lambda(&["acc", "e"], app("union", [name("acc"), rhs])),
            ],
        )
    }

    #[test]
    fn union_preserves_first_literal_occurrences_for_the_nested_fallback() {
        let rhs = app(
            "Set",
            [select(
                app(
                    "Set",
                    [
                        variant("Take", string("alpha")),
                        variant("Take", string("omega")),
                    ],
                ),
                string("none"),
            )],
        );
        let expr = union_fold(
            app("Set", [int(1)]),
            app("Set", [string("omega")]),
            rhs,
            "fold",
        );
        let output = render(&expr, false, &[], &[]);
        assert!(output.contains("UNION") && output.contains("LET RECURSIVE q_fold_4"));
        assert!(output.find("\"alpha\"").unwrap() < output.find("\"omega\"").unwrap());
    }

    #[test]
    fn union_keeps_the_recursive_binding_if_its_name_is_a_literal() {
        let expr = union_fold(
            app("Set", [int(1)]),
            app("Set", [string("omega")]),
            app("Set", [string("q_acc_2")]),
            "fold",
        );
        let output = render(&expr, false, &[], &[]);
        assert!(output.contains("LET RECURSIVE q_fold_1"), "{output}");
        assert!(!output.contains("UNION"), "{output}");
    }

    #[test]
    fn union_uses_the_seed_and_emits_the_rhs_in_its_lexical_scope() {
        let collection = app("Set", [string("a"), string("b")]);
        let rhs = let_in(
            "local",
            lambda(&["acc"], app("Set", [name("acc")])),
            app("local", [name("e")]),
        );
        let expr = union_fold(collection, app("Set", [string("seed")]), rhs, "fold");
        let output = render(&expr, false, &[], &[]);
        assert!(!output.contains("LET RECURSIVE"), "{output}");
        assert_eq!(
            check(
                &expr,
                &app("Set", [string("a"), string("b"), string("seed")]),
                false
            ),
            Ok(("complete".into(), 1)),
        );
        let seed = app("Set", [int(9)]);
        assert_eq!(
            check(
                &union_fold(
                    app("Set", []),
                    seed.clone(),
                    app("Set", [name("e")]),
                    "fold"
                ),
                &seed,
                false
            ),
            Ok(("complete".into(), 1)),
        );
        let expr = union_fold(
            app("Set", [int(1), int(2)]),
            seed,
            let_in("acc", app("Set", [name("e")]), name("acc")),
            "fold",
        );
        assert!(!render(&expr, false, &[], &[]).contains("LET RECURSIVE"));
        assert_eq!(
            check(&expr, &app("Set", [int(1), int(2), int(9)]), false),
            Ok(("complete".into(), 1))
        );
    }

    #[test]
    fn union_refuses_free_accumulator_references_and_shadowed_operators() {
        let set = app("Set", [int(1), int(2)]);
        for rhs in [
            name("acc"),
            app("acc", [name("e")]),
            let_in("acc", name("acc"), name("acc")),
            let_in(
                "f",
                lambda(&["x"], app("union", [name("acc"), app("Set", [name("x")])])),
                app("f", [name("e")]),
            ),
        ] {
            let expr = union_fold(set.clone(), app("Set", [int(9)]), rhs, "fold");
            assert!(render(&expr, false, &[], &[]).contains("LET RECURSIVE"));
        }
        let expr = union_fold(set, app("Set", [int(9)]), app("Set", [name("e")]), "fold");
        assert!(render(&expr, false, &["union"], &[]).contains("LET RECURSIVE"));
        assert!(render(&expr, false, &[], &["union"]).contains("LET RECURSIVE"));

        let list = app("List", [int(1), int(2)]);
        let expr = union_fold(list, app("Set", [int(9)]), app("Set", [name("e")]), "foldl");
        let output = render(&expr, false, &[], &[]);
        assert!(
            output.contains("Head(") && output.contains("Tail("),
            "{output}"
        );
        assert_eq!(
            check(&expr, &app("Set", [int(1), int(2), int(9)]), false),
            Ok(("complete".into(), 1))
        );
    }
    #[test]
    fn malformed_rhs_fails_closed_even_under_a_shadowing_binding() {
        for rhs in [
            json!({"kind": "future", "expr": name("e")}),
            json!({"kind": "app", "opcode": "Set", "args": null}),
            json!({"kind": "lambda", "params": [null], "expr": name("e")}),
            json!({"kind": "let", "expr": name("e")}),
        ] {
            assert!(!independent(&lambda(&["acc"], rhs), Some("acc")));
        }
    }

    #[test]
    fn generated_binding_does_not_intern_a_payload_early() {
        let ordinary = select(
            app("Set", [variant("Take", string("ordinary"))]),
            string("seed"),
        );
        let output = render(&ordinary, false, &[], &[]);
        let seed_binding = output
            .split_whitespace()
            .find(|word| word.starts_with("q_seed_"))
            .unwrap();
        let payload = string(seed_binding);
        let expr = select(
            app("Set", [variant("Take", payload.clone())]),
            string("seed"),
        );
        let output = render(&expr, false, &[], &[]);
        assert!(!output.contains(&format!("{seed_binding} ==")), "{output}");
        assert_eq!(check(&expr, &payload, false), Ok(("complete".into(), 1)));
    }
}
