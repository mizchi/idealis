use idealis_check::{Kind, conform, project, questions};
use idealis_spec::{Claim, Rule};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};

enum Query<'a> {
    All,
    Rule(&'a str),
    Check { model: &'a str, check: &'a str },
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Matched,
    Unknown,
    Unlinked,
    Mismatch,
    Invalid,
}

impl Status {
    fn exit(self) -> i32 {
        match self {
            Self::Matched => 0,
            Self::Mismatch => 1,
            Self::Invalid => 2,
            Self::Unknown | Self::Unlinked => 3,
        }
    }
}

/// What `law-check` changes in a traceability report (plan 0145).
#[derive(Clone, Copy, Default)]
pub(crate) struct LawOptions {
    /// Report only rules declared as laws.
    pub laws_only: bool,
    /// A law with no rejecting example is not established.
    pub require_calibration: bool,
}

pub(crate) fn run(spec_path: &str, mut flags: &[String], workspace: bool, mut laws: LawOptions) {
    let mut query = workspace.then_some(Query::All);
    let mut require_integration = false;
    let mut root = None;
    let mut document = None;
    let mut budget = None;
    while let [flag, args @ ..] = flags {
        match (flag.as_str(), args) {
            ("--require-integration", rest) if workspace && !require_integration => {
                require_integration = true;
                flags = rest;
            }
            ("--law", [id, rest @ ..]) if laws.laws_only && matches!(query, Some(Query::All)) => {
                query = Some(Query::Rule(id.strip_prefix('#').unwrap_or(id)));
                flags = rest;
            }
            ("--require-calibration", rest) if workspace && !laws.require_calibration => {
                laws.require_calibration = true;
                flags = rest;
            }
            ("--rule", [id, rest @ ..]) if query.is_none() => {
                query = Some(Query::Rule(id.strip_prefix('#').unwrap_or(id)));
                flags = rest;
            }
            ("--check", [model, check, rest @ ..]) if query.is_none() => {
                query = Some(Query::Check { model, check });
                flags = rest;
            }
            ("--root", [directory, rest @ ..]) if root.is_none() => {
                root = Some(directory.as_str());
                flags = rest;
            }
            ("--document", [path, rest @ ..]) if document.is_none() => {
                document = Some(path.as_str());
                flags = rest;
            }
            ("--max-states", [limit, rest @ ..]) if budget.is_none() => {
                budget = Some(
                    limit
                        .parse()
                        .unwrap_or_else(|_| crate::fail("invalid --max-states")),
                );
                flags = rest;
            }
            _ => crate::usage(),
        }
    }
    let Some(query) = query else { crate::usage() };
    let result = report(
        spec_path,
        query,
        Path::new(root.unwrap_or(".")),
        document,
        budget.unwrap_or_else(|| idealis_check::Budget::default().states),
        require_integration,
        laws,
    );
    let (status, output) = result.unwrap_or_else(|error| crate::fail(&error));
    println!("{}", serde_json::to_string_pretty(&output).expect("JSON"));
    if status != Status::Matched {
        std::process::exit(status.exit());
    }
}

fn report(
    spec_path: &str,
    query: Query<'_>,
    root: &Path,
    document: Option<&str>,
    budget: usize,
    require_integration: bool,
    laws: LawOptions,
) -> Result<(Status, Value), String> {
    let read =
        |path: &str| std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"));
    let spec = idealis_spec::read_spec(Path::new(spec_path))?;
    let rendered = document.map(read).transpose()?;
    let mut status = Status::Matched;
    let mut rules = Vec::new();
    let mut integration_count = 0;
    let mut models = BTreeMap::new();
    for rule in &spec.rules {
        if matches!(query, Query::Rule(id) if id != rule.id)
            || (laws.laws_only && rule.law.is_none())
        {
            continue;
        }
        let mut rule_status = Status::Matched;
        let mut claims = Vec::new();
        for (claim, clause) in rule.claims.iter().map(|claim| (claim, None)).chain(
            rule.clauses
                .iter()
                .filter_map(|clause| clause.claim.as_ref().map(|claim| (claim, Some(clause)))),
        ) {
            if matches!(query, Query::Check { model, check } if claim.model != model || claim.check != check)
            {
                continue;
            }
            let mut row = json!({
                "model": claim.model,
                "check": claim.check,
                "expected": claim.expect,
            });
            if let Some(clause) = clause {
                row["clause"] = json!({"id": clause.id, "text": clause.text});
            }
            if claim.integration {
                integration_count += 1;
                row["integration"] = json!(true);
            }
            // Only an integration claim reads the contexts the
            // specification assigns the facade's instances to (#326).
            let model = models
                .entry((claim.model.as_str(), claim.integration))
                .or_insert_with(|| {
                    project::load_spec_model(
                        &root.join(&claim.model).to_string_lossy(),
                        claim.integration.then_some(Path::new(spec_path)),
                    )
                });
            let result = model.as_ref().map_err(Clone::clone).and_then(|model| {
                if claim.integration {
                    if model.integration_contexts.len() < 2 {
                        return Err(format!("{}: facade needs a shared state with write and read ports in different bounded contexts", claim.model));
                    }
                    row["contexts"] = json!(model.integration_contexts);
                }
                evidence(&model.model, claim, budget)
            });
            let claim_status = match result {
                Ok(evidence) => {
                    let broken = claim.check != idealis_model::DECLARATIONS
                        && evidence["diagnostics"].as_array().is_some_and(|entries| {
                            entries
                                .iter()
                                .any(|entry| entry["kind"] == "declaration_violation")
                        });
                    let status = match evidence["verdict"].as_str() {
                        _ if broken => Status::Invalid,
                        // #283: a check the model skips gives no evidence either way.
                        Some("empty" | "unknown" | "skipped") => Status::Unknown,
                        Some(verdict) if verdict == claim.expect => Status::Matched,
                        _ => Status::Mismatch,
                    };
                    row["evidence"] = evidence;
                    status
                }
                Err(error) => {
                    row["diagnostic"] = json!(error);
                    Status::Invalid
                }
            };
            row["status"] = json!(claim_status);
            rule_status = rule_status.max(claim_status);
            claims.push(row);
        }
        if claims.is_empty() {
            if matches!(query, Query::Check { .. }) {
                continue;
            }
            rule_status = Status::Unlinked;
        }
        let mut row =
            json!({"id": rule.id, "text": rule.text, "status": rule_status, "claims": claims});
        if let (Some(path), Some(rendered)) = (document, rendered.as_deref()) {
            row["document"] = locate_rule(path, rendered, rule)?;
        }
        if let Some(context) = &rule.context {
            row["context"] = json!(context);
        }
        if let Some(reason) = &rule.unformalized {
            row["unformalized"] = json!(reason);
        }
        if let Some(record) = &rule.law {
            let mut law = json!({
                "authority": record.authority, "assumes": record.assumes, "limits": record.limits,
            });
            let model = rule
                .claims
                .first()
                .and_then(|claim| models.get(&(claim.model.as_str(), claim.integration)))
                .and_then(|model| model.as_ref().ok());
            if let Some(model) = model {
                let examples = idealis_spec::evaluate_law_examples(&model.model, rule)
                    .expect("a law with a claim has an example report");
                rule_status = rule_status.max(law_status(examples.status, laws));
                law["examples"] = json!(examples);
                law["derivedLimits"] = derived_limits(
                    &model.model,
                    &rule.claims[0].check,
                    &row["claims"][0]["evidence"]["verdict"],
                );
            }
            row["law"] = law;
            row["status"] = json!(rule_status);
        }
        rules.push(row);
        status = status.max(rule_status);
    }
    if rules.is_empty() {
        if let Query::Rule(id) = query {
            return Err(format!("{spec_path}: no rule named {id}"));
        }
        status = Status::Unlinked;
    }
    let mut output =
        json!({"spec": spec.id, "source": spec_path, "status": status, "rules": rules});
    if require_integration && integration_count == 0 {
        status = Status::Invalid;
        output["status"] = json!(status);
        output["diagnostic"] = json!("specification contains no cross-context integration claim");
    }
    Ok((status, output))
}

fn locate_rule(path: &str, rendered: &str, rule: &Rule) -> Result<Value, String> {
    let heading = format!("### {}", rule.id);
    let mut matches = rendered
        .lines()
        .enumerate()
        .filter(|(_, line)| *line == heading);
    let (Some((line, _)), None) = (matches.next(), matches.next()) else {
        return Err(format!("{path}: expected one heading for {}", rule.id));
    };
    let text = rule
        .text
        .get("ja")
        .or_else(|| rule.text.get("default"))
        .or_else(|| rule.text.values().next())
        .ok_or_else(|| format!("{path}: {} has no rule text", rule.id))?;
    let expected = format!("\n{text}\n\n");
    if !rendered
        .lines()
        .skip(line + 1)
        .take(expected.lines().count())
        .eq(expected.lines())
    {
        return Err(format!(
            "{path}: rendered rule {} differs from the specification",
            rule.id
        ));
    }
    Ok(json!({"path": path, "line": line + 1}))
}

fn law_status(status: idealis_spec::LawExamplesStatus, laws: LawOptions) -> Status {
    use idealis_spec::LawExamplesStatus as Law;
    match status {
        Law::Matched => Status::Matched,
        Law::Uncalibrated if laws.require_calibration => Status::Unknown,
        Law::Uncalibrated => Status::Matched,
        Law::Unsupported => Status::Unknown,
        Law::Mismatch => Status::Mismatch,
        Law::Invalid => Status::Invalid,
    }
}

/// The conditions the claim was checked under, shown beside the law's own
/// limits so that its text is never read without them.
fn derived_limits(model: &idealis_model::Model, check: &str, verdict: &Value) -> Value {
    // A temporal claim is answered by the explicit checker under its own
    // fairness when it overrides the model's (`conform::witness`).
    let temporal = model
        .temporal
        .iter()
        .find(|property| property.name == check);
    let assumed = temporal
        .and_then(|property| property.fairness.as_ref())
        .unwrap_or(&model.fairness);
    let fairness: Vec<String> = assumed.iter().map(ToString::to_string).collect();
    json!({
        "checker": if temporal.is_some() { "explicit" } else { "reference" },
        "scope": model.scope.sizes,
        "ints": model.scope.ints.map(|(low, high)| [low, high]),
        "steps": model.scope.steps,
        "fairness": fairness,
        "verdict": verdict,
    })
}

fn evidence(model: &idealis_model::Model, claim: &Claim, budget: usize) -> Result<Value, String> {
    let question = questions(model)
        .into_iter()
        .find(|question| question.name == claim.check)
        .ok_or_else(|| format!("{}: no check named {}", claim.model, claim.check))?;
    let valid = match question.kind {
        Kind::Reachable => matches!(claim.expect.as_str(), "reachable" | "unreachable"),
        _ => matches!(claim.expect.as_str(), "holds" | "violated"),
    };
    if !valid {
        return Err(format!(
            "{}: invalid expectation {} for {}",
            claim.model, claim.expect, claim.check
        ));
    }
    conform::witness(model, &claim.check, budget)
}
