use idealis_check::{Kind, Support};
use serde_json::{Value, json};

fn witness_support(support: &Support) -> Value {
    match support {
        Support::Yes(_) => json!({"status": "supported"}),
        Support::No(reason) => json!({"status": "unsupported", "reason": reason}),
    }
}

pub(super) fn report(model: &idealis_model::Model) -> Value {
    let checkers = idealis_check::checkers();
    // #283: properties the config skips take no part in support.
    let selected = model.asking(idealis_model::DECLARATIONS);
    let finite_rprob = match rprob::safety_support(&selected) {
        Ok(()) => Support::Yes(idealis_check::Coverage::Complete),
        Err(error) => Support::No(error.to_string()),
    };
    let questions = idealis_check::questions(model)
        .into_iter()
        .map(|question| {
            // #283: a question the config skips is not checked by any checker.
            if let Some(reason) = model.skipped(&question.name) {
                let checkers = checkers
                    .iter()
                    .map(|checker| {
                        json!({"checker": checker.name(), "status": "skipped", "reason": reason})
                    })
                    .collect::<Vec<_>>();
                let witness = json!({"status": "skipped", "reason": reason});
                return json!({"question": question, "checkers": checkers, "rprobWitness": witness});
            }
            let mut witness = Value::Null;
            let checkers = checkers
                .iter()
                .map(|checker| {
                    let name = checker.name();
                    let support = if name == "rprob"
                        && !matches!(question.kind, Kind::Temporal | Kind::AlwaysReachable)
                    {
                        finite_rprob.clone()
                    } else {
                        checker.supports(&model.asking(&question.name), &question)
                    };
                    if name == "rprob" {
                        witness = witness_support(&support);
                    }
                    match support {
                        Support::Yes(coverage) => {
                            json!({"checker": name, "status": "supported", "coverage": coverage})
                        }
                        Support::No(reason) => {
                            json!({"checker": name, "status": "unsupported", "reason": reason})
                        }
                    }
                })
                .collect::<Vec<_>>();
            json!({"question": question, "checkers": checkers, "rprobWitness": witness})
        })
        .collect::<Vec<_>>();
    json!({
        "questions": questions,
        "scopeWitness": {
            "question": idealis_model::SCOPE,
            "reference": {"status": "supported"},
            "rprob": witness_support(&finite_rprob)
        }
    })
}
