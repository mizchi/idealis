//! idealis-check <model> [--checker auto|reference|explicit|sat|rprob|all] [--question NAME] [--max-states N] [--sat-steps N]
//! idealis-check capabilities <model>
//! idealis-check refinements <model> [--type NAME] [--max-work N]
//! idealis-check generate <model> rust|typescript|typescript-types|go|moonbit|ir|source-view|schema|states|glossary|glossary-localized|dictionary|pbt-cases|pbt-typescript|pbt-go|pbt-data-cases|pbt-data-typescript|branch-map
//! idealis-check generate <project> rust|typescript|typescript-types|go|moonbit|schema --public
//! idealis-check generate <model> source-view|dictionary --spec <FILE.spec.ideal>
//! idealis-check contracts <model.project.ideal> [--max-states N] [--max-arguments N]
//! idealis-check dead-code <model> [--instances ACTION] [--max-states N] [--max-arguments N]
//! idealis-check coverage <model> [--instances] [--branch-map PATH] [--max-states N] [--max-arguments N]
//! idealis-check deadlock <model> [--unless REACHABLE] [--ignore-stutter] [--max-states N] [--max-arguments N]
//! idealis-check mutate <model> [--list] [--checker NAME] [--max-states N] [--min-score X]
//! idealis-check refines <detailed> <abstract> [--max-states N] [--abstract-config NAME]
//! idealis-check inductive <model> [--max-work N]
//! idealis-check branches <model> <action> [--branch-map PATH] [--max-states N] [--max-arguments N]
//! idealis-check witness <model> <question> [--checker rprob] [--args JSON] [--max-states N] [--max-arguments N] [--states]
//! idealis-check witness-step <model> <action> <predicate> [--max-states N] [--max-arguments N] [--states]
//! idealis-check observation-pair <model> <request.json|-> [--max-states N] [--states]
//! idealis-check lean-oracle <model> <file.lean> [--max-states N]
//! idealis-check record-itf <source-label> <recording.json|->
//! idealis-check replay-itf <model> <trace.itf.json|->
//! idealis-check checker-request <model> <question> [--max-states N]
//! idealis-check checker-verify <request.json> <reply.json|->
//! idealis-check spec-compile <FILE.spec.ideal>
//! idealis-check spec-index <FILE.spec.ideal> [ID] [--root DIR]
//! idealis-check outline <model.ideal>
//! idealis-check spec-imports <FILE.spec.ideal>
//! idealis-check spec-check <FILE.spec.ideal|spec.json> [--root DIR] [--max-states N] [--require-integration]
//! idealis-check text-lint <file.ideal>...
//! idealis-check law-check <FILE.spec.ideal|spec.json> [--law ID] [--root DIR] [--max-states N] [--require-calibration]
//! idealis-check traceability <FILE.spec.ideal|spec.json> (--rule ID | --check MODEL CHECK) [--root DIR] [--document PATH] [--max-states N]
//! idealis-check impact <model> <state> [--spec SPEC.ideal|SPEC.json [--root DIR]]
//! idealis-check upgrade <model.ideal> [--indent]
//! idealis-check fmt [--check] <file.ideal>… | -
//! Answers every question of an Idealis model, or one, and prints JSON. Exits
//! 1 when two definite answers disagree, 2 on a usage or model error.
use idealis_check::{Selection, Verdict};
mod capabilities;
mod impact;
mod lean_oracle;
mod traceability;

/// Subcommands; a first argument that is none of these is a model to check.
const COMMANDS: &[&str] = &[
    "upgrade",
    "inductive",
    "refines",
    "capabilities",
    "explain",
    "refinements",
    "text-lint",
    "outline",
    "spec-imports",
    "spec-compile",
    "spec-index",
    "traceability",
    "spec-check",
    "law-check",
    "impact",
    "component",
    "contracts",
    "checker-request",
    "checker-verify",
    "dead-code",
    "deadlock",
    "mutate",
    "coverage",
    "branches",
    "lean-oracle",
    "witness",
    "witness-step",
    "validate",
    "record-itf",
    "replay-itf",
    "observation-pair",
    "generate",
    "upgrade-header",
    "fmt",
    "limits",
];
/// Subcommands that check one configuration of a model with configs
/// (plan 0166); the others refuse such a model.
const CONFIG_COMMANDS: &[&str] = &[
    "inductive",
    "refines",
    "capabilities",
    "dead-code",
    "deadlock",
    "mutate",
    "witness",
    "witness-step",
    "generate",
    "validate",
    "observation-pair",
];

/// Subcommands that read no model of a `.ideal` file, so they refuse
/// `--model` (issue #248). Every other command reads the model it names,
/// and needs `--model` for a file with several, except a plain check.
const MODELLESS_COMMANDS: &[&str] = &[
    "text-lint",
    "outline",
    "spec-imports",
    "spec-compile",
    "spec-index",
    "traceability",
    "spec-check",
    "law-check",
    "component",
    "checker-verify",
    "record-itf",
    "upgrade-header",
    "fmt",
    "limits",
];

/// Remove `FLAG NAME` (`--config` or `--model`) from the arguments.
fn take_flag(arguments: &mut Vec<String>, flag: &str) -> Option<String> {
    let at = arguments.iter().position(|argument| argument == flag)?;
    if at + 1 >= arguments.len() {
        usage();
    }
    let name = arguments.remove(at + 1);
    arguments.remove(at);
    if arguments.iter().any(|argument| argument == flag) {
        fail(&format!("{flag} can be specified once"));
    }
    Some(name)
}

fn main() {
    let mut arguments: Vec<String> = std::env::args().skip(1).collect();
    if matches!(arguments.as_slice(), [flag] if flag == "--help" || flag == "-h") {
        println!("{USAGE}");
        return;
    }
    let config = take_flag(&mut arguments, "--config");
    let selected_model = take_flag(&mut arguments, "--model");
    if selected_model.is_some()
        && let Some(command) = arguments.first()
        && MODELLESS_COMMANDS.contains(&command.as_str())
    {
        fail(&format!("{command} does not take --model"));
    }
    idealis_check::project::select_model(selected_model.as_deref());
    let mut limits = idealis_model::Limits::default();
    while let Some(at) = arguments.iter().position(|argument| argument == "--limit") {
        if at + 1 >= arguments.len() {
            usage();
        }
        let set = arguments.remove(at + 1);
        arguments.remove(at);
        limits.read(&set).unwrap_or_else(|error| fail(&error));
    }
    idealis_check::project::set_limits(limits.clone());
    if arguments == ["limits"] {
        print!("{}", limits_table(&limits));
        return;
    }
    if config.is_some()
        && let Some(command) = arguments.first()
        && COMMANDS.contains(&command.as_str())
        && !CONFIG_COMMANDS.contains(&command.as_str())
    {
        fail(&format!("{command} does not take --config"));
    }
    let config = config.as_deref();
    if let Some((command, args)) = arguments.split_first()
        && command == "fmt"
    {
        let check = args.first().is_some_and(|arg| arg == "--check");
        let paths = &args[usize::from(check)..];
        if paths.is_empty() {
            usage();
        }
        if paths == ["-"] {
            let mut source = String::new();
            std::io::Read::read_to_string(&mut std::io::stdin(), &mut source)
                .unwrap_or_else(|error| fail(&format!("stdin: {error}")));
            let formatted = idealis_check::project::format_source(&source)
                .unwrap_or_else(|error| fail(&format!("stdin: {error}")));
            print!("{formatted}");
            return;
        }
        let mut unformatted = false;
        for path in paths {
            let source = std::fs::read_to_string(path)
                .unwrap_or_else(|error| fail(&format!("{path}: {error}")));
            let formatted = idealis_check::project::format_source(&source)
                .unwrap_or_else(|error| fail(&format!("{path}: {error}")));
            if formatted == source {
                continue;
            }
            if check {
                println!("{path}");
                unformatted = true;
            } else {
                std::fs::write(path, formatted)
                    .unwrap_or_else(|error| fail(&format!("{path}: {error}")));
            }
        }
        if unformatted {
            std::process::exit(1);
        }
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && (command == "upgrade" || command == "upgrade-header")
    {
        let (path, indent) = match args {
            [path] => (path, false),
            [path, flag] if flag == "--indent" => (path, true),
            _ => usage(),
        };
        let text =
            idealis_check::project::upgrade(path, indent).unwrap_or_else(|error| fail(&error));
        print!("{text}");
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "capabilities"
    {
        let [path] = args else { usage() };
        let (model, omitted) = load_model_config(path, config);
        for part in &omitted {
            eprintln!("omitted by the adapter: {} ({})", part.name, part.reason);
        }
        if !omitted.is_empty() {
            fail("capabilities requires a complete model; the IR has adapter omissions");
        }
        let report = capabilities::report(&model);
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
        return;
    }
    if let [command, path, flags @ ..] = arguments.as_slice()
        && command == "explain"
    {
        explain(path, flags);
        return;
    }
    if let [command, path, flags @ ..] = arguments.as_slice()
        && command == "refinements"
    {
        check_refinements(path, flags);
        return;
    }
    if let [command, paths @ ..] = arguments.as_slice()
        && command == "text-lint"
    {
        if paths.is_empty() {
            usage();
        }
        for path in paths {
            let source = std::fs::read_to_string(path)
                .unwrap_or_else(|error| fail(&format!("{path}: {error}")));
            warn_on_long_text(path, &source);
        }
        return;
    }
    if let [command, model] = arguments.as_slice()
        && command == "outline"
    {
        let outline = idealis_check::project::outline(model).unwrap_or_else(|error| fail(&error));
        println!("{}", serde_json::to_string(&outline).expect("JSON"));
        return;
    }
    if let [command, spec] = arguments.as_slice()
        && command == "spec-imports"
    {
        let source =
            std::fs::read_to_string(spec).unwrap_or_else(|error| fail(&format!("{spec}: {error}")));
        let imports = idealis_spec::specification_imports(&source)
            .unwrap_or_else(|error| fail(&format!("{spec}:{error}")));
        println!("{}", serde_json::to_string(&imports).expect("JSON"));
        return;
    }
    if let [command, spec] = arguments.as_slice()
        && command == "spec-compile"
    {
        let loaded = idealis_spec::load_specification(std::path::Path::new(spec))
            .unwrap_or_else(|error| fail(&error));
        for (path, source) in &loaded.files {
            warn_on_long_text(&path.to_string_lossy(), source);
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&loaded.document).expect("JSON")
        );
        return;
    }
    if let [command, spec, filter @ ..] = arguments.as_slice()
        && command == "spec-index"
    {
        let (id, root) = match filter {
            [] => (None, "."),
            [id] => (Some(id.as_str()), "."),
            [flag, root] if flag == "--root" => (None, root.as_str()),
            [id, flag, root] if flag == "--root" => (Some(id.as_str()), root.as_str()),
            _ => usage(),
        };
        let filter = id.map(|id| id.strip_prefix('#').unwrap_or(id));
        let root = if root == "." {
            std::path::Path::new("")
        } else {
            std::path::Path::new(root)
        };
        let spec = std::path::Path::new(spec);
        let mut loaded =
            idealis_spec::load_specification(spec).unwrap_or_else(|error| fail(&error));
        // The facade's instances are in the contexts the specification
        // assigns them (#326).
        let facade = loaded.document["facade"].as_str().map(str::to_owned);
        let unresolved: Vec<_> = loaded
            .models
            .iter()
            .filter_map(|model| {
                idealis_check::project::index_spec_model(
                    &root.join(model),
                    model,
                    &mut loaded.index,
                    (facade.as_deref() == Some(model.as_str())).then_some(spec),
                )
                .err()
                .map(|diagnostic| serde_json::json!({"model": model, "diagnostic": diagnostic}))
            })
            .collect();
        let report = serde_json::json!({
            "symbols": loaded.index.report(filter), "unresolvedModels": unresolved
        });
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
        return;
    }
    if let [command, spec, flags @ ..] = arguments.as_slice()
        && matches!(
            command.as_str(),
            "traceability" | "spec-check" | "law-check"
        )
    {
        let laws = traceability::LawOptions {
            laws_only: command == "law-check",
            ..Default::default()
        };
        traceability::run(spec, flags, command != "traceability", laws);
        return;
    }
    if let [command, path, state, flags @ ..] = arguments.as_slice()
        && command == "impact"
    {
        let report = impact::run(path, state, flags).unwrap_or_else(|error| fail(&error));
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "component"
    {
        let [_] = args else { usage() };
        fail(
            "component descriptors are no longer read: declare the component as export model in \
             .ideal and check the project that instantiates it",
        );
    }
    if let [command, path, flags @ ..] = arguments.as_slice()
        && command == "contracts"
    {
        let result =
            idealis_check::project::check_contracts(path, search_limits(flags, None).budget())
                .unwrap_or_else(|error| fail(&error));
        println!("{}", serde_json::to_string_pretty(&result).expect("JSON"));
        match result["status"].as_str() {
            Some("matched") => return,
            Some("mismatch") => std::process::exit(1),
            _ => std::process::exit(3),
        }
    }
    if let Some((command, args)) = arguments.split_first() {
        use idealis_check::conform::external;
        match (command.as_str(), args) {
            ("checker-request", [path, question, flags @ ..]) => {
                let limits = search_limits(flags, None);
                if limits.arguments.is_some() {
                    usage();
                }
                let (model, omitted) = load_model(path);
                if !omitted.is_empty() {
                    fail("checker-request requires a complete model; the IR has adapter omissions");
                }
                let budget = idealis_check::Budget {
                    states: limits.budget().states,
                    ..idealis_check::Budget::default()
                };
                let request = external::request(&model, question, budget)
                    .unwrap_or_else(|error| fail(&error));
                println!("{}", serde_json::to_string_pretty(&request).expect("JSON"));
                return;
            }
            ("checker-verify", [request, reply]) if request != "-" => {
                let report = external::verify(read_request(request), read_request(reply))
                    .unwrap_or_else(|error| fail(&error));
                println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
                if report["verdict"] == "error" {
                    std::process::exit(2);
                }
                if report["status"] != "verified" {
                    std::process::exit(3);
                }
                return;
            }
            ("checker-request" | "checker-verify", _) => usage(),
            _ => {}
        }
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "dead-code"
    {
        dead_code(args, config);
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "deadlock"
    {
        deadlock(args, config);
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "mutate"
    {
        mutate(args, config);
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "inductive"
    {
        inductive(args, config);
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "refines"
    {
        refines(args, config);
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "coverage"
    {
        let [path, flags @ ..] = args else { usage() };
        let limits = parse_search_limits(flags, Some("--branch-map"), Some("--instances"));
        let report = idealis_check::conform::coverage_report_with_instances(
            path,
            limits.budget(),
            limits.selected,
            limits.flag_set,
        )
        .unwrap_or_else(|error| fail(&error));
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
        match report["status"].as_str() {
            Some("clear") => return,
            Some("unreachable" | "expectation_mismatch") => std::process::exit(1),
            _ => std::process::exit(3),
        }
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "branches"
    {
        let [path, action, flags @ ..] = args else {
            usage()
        };
        refuse_alternatives(path, action);
        let limits = search_limits(flags, Some("--branch-map"));
        let report = idealis_check::conform::update_branch_report_with_map(
            path,
            action,
            limits.budget(),
            limits.selected,
        )
        .unwrap_or_else(|error| fail(&error));
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "lean-oracle"
    {
        lean_oracle::run(args);
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && matches!(command.as_str(), "witness" | "witness-step")
    {
        let (path, target, predicate, flags) = match (command.as_str(), args) {
            ("witness", [path, question, flags @ ..]) => (path, question, None, flags),
            ("witness-step", [path, action, predicate, flags @ ..]) => {
                (path, action, Some(predicate), flags)
            }
            _ => usage(),
        };
        if predicate.is_some() {
            refuse_alternatives(path, target);
        }
        let mut flags = flags.to_vec();
        // One value of an `always reachable` property's parameters (#448).
        let asked = (flags.iter().position(|flag| flag == "--args"))
            .filter(|&at| predicate.is_none() && at + 1 < flags.len())
            .map(|at| flags.drain(at..at + 2).nth(1).expect("two flags"));
        let limits = parse_search_limits(
            &flags,
            predicate.is_none().then_some("--checker"),
            Some("--states"),
        );
        let asked: Option<serde_json::Value> = asked.map(|asked| {
            serde_json::from_str(&asked)
                .unwrap_or_else(|error| fail(&format!("--args is not JSON: {error}")))
        });
        if limits.selected.is_some_and(|checker| checker != "rprob") {
            fail("witness --checker accepts rprob");
        }
        let (model, omitted) = load_model_config(path, config);
        if !omitted.is_empty() {
            fail(&format!(
                "{command} requires a complete model; the IR has adapter omissions"
            ));
        }
        if predicate.is_none()
            && limits.arguments.is_some()
            && model.temporal.iter().any(|check| &check.name == target)
        {
            fail("--max-arguments applies to finite witness search");
        }
        let budget = limits.budget();
        let mut report = match predicate {
            Some(predicate) => idealis_check::conform::transition_witness_with_budget(
                &model, target, predicate, budget,
            ),
            None if asked.is_some() && limits.selected.is_some() => {
                idealis_check::conform::rprob_witness_for_arguments(
                    &model,
                    target,
                    &asked.unwrap_or_default(),
                    budget.states,
                    limits.arguments,
                )
            }
            None if asked.is_some() => idealis_check::conform::witness_for_arguments(
                &model,
                target,
                &asked.unwrap_or_default(),
                budget,
            ),
            None if limits.selected.is_some() && limits.arguments.is_some() => {
                idealis_check::conform::rprob_witness_with_budget(&model, target, budget)
            }
            None if limits.selected.is_some() => {
                idealis_check::conform::rprob_witness(&model, target, budget.states)
            }
            None if limits.arguments.is_none() => {
                idealis_check::conform::witness(&model, target, budget.states)
            }
            None => idealis_check::conform::witness_with_budget(&model, target, budget),
        }
        .unwrap_or_else(|error| fail(&error));
        // The state after each command (#314).
        if limits.flag_set {
            idealis_check::conform::add_states(&model, &mut report)
                .unwrap_or_else(|error| fail(&format!("{command} --states: {error}")));
        }
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
        return;
    }
    if let [command, model, request] = arguments.as_slice()
        && command == "validate"
    {
        validate_request(model, request, config);
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && matches!(command.as_str(), "record-itf" | "replay-itf")
    {
        use idealis_check::conform::itf;
        let [source, input] = args else { usage() };
        if command == "record-itf" {
            let trace =
                itf::record_itf(source, &read_request(input)).unwrap_or_else(|error| fail(&error));
            println!("{}", serde_json::to_string_pretty(&trace).expect("JSON"));
        } else {
            let (model, omitted) = load_model(source);
            if !omitted.is_empty() {
                fail("replay-itf requires a complete model; the IR has adapter omissions");
            }
            let report =
                itf::replay_itf(&model, &read_request(input)).unwrap_or_else(|error| fail(&error));
            println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
            if matches!(report, itf::ReplayResult::Mismatch { .. }) {
                std::process::exit(1);
            }
        }
        return;
    }
    if let Some((command, args)) = arguments.split_first()
        && command == "observation-pair"
    {
        let [path, request, flags @ ..] = args else {
            usage()
        };
        let limits = parse_search_limits(flags, None, Some("--states"));
        if limits.arguments.is_some() {
            usage();
        }
        let budget = limits
            .states
            .unwrap_or(idealis_check::Budget::default().states);
        let (model, omitted) = load_model_config(path, config);
        if !omitted.is_empty() {
            fail("observation-pair requires a complete model; the IR has adapter omissions");
        }
        let query = read_request(request);
        let mut report = idealis_check::conform::observation_pair(&model, &query, budget)
            .unwrap_or_else(|error| fail(&error));
        if limits.flag_set {
            idealis_check::conform::add_states(&model, &mut report)
                .unwrap_or_else(|error| fail(&format!("observation-pair --states: {error}")));
        }
        println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
        return;
    }
    if let [command, path, target, flags @ ..] = arguments.as_slice()
        && command == "generate"
    {
        // The specification names the model, so the model's terms and
        // contexts come from the one given here (#326).
        let (public, specification) = match flags {
            [] => (false, None),
            [flag] if flag == "--public" => (true, None),
            [flag, file] if flag == "--spec" => (false, Some(std::path::Path::new(file))),
            _ => usage(),
        };
        if specification.is_some() && !matches!(target.as_str(), "source-view" | "dictionary") {
            fail("generate takes --spec for source-view and dictionary");
        }
        if config.is_some()
            && (public || matches!(target.as_str(), "branch-map" | "source-view" | "dictionary"))
        {
            fail(
                "generate takes --config for one model, not for --public, branch-map, source-view or dictionary",
            );
        }
        if target == "branch-map" && !public {
            let map = idealis_check::conform::generate_branch_map(path)
                .unwrap_or_else(|error| fail(&error));
            println!("{}", serde_json::to_string_pretty(&map).expect("JSON"));
            return;
        }
        if target == "source-view" && !public {
            let view = idealis_check::project::source_view(path, specification)
                .unwrap_or_else(|error| fail(&error));
            println!("{}", serde_json::to_string_pretty(&view).expect("JSON"));
            return;
        }
        if target == "dictionary" && !public {
            let specification = specification
                .unwrap_or_else(|| fail("generate dictionary requires --spec FILE.spec.ideal"));
            let report = idealis_check::project::dictionary_report(path, specification)
                .unwrap_or_else(|error| fail(&error));
            println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
            return;
        }
        // The model before its config, for Rust bindings that serve every
        // config with the same types (#315).
        let mut configurable = None;
        let (model, source) = if public {
            let (mut model, exports) = idealis_check::project::load_public_binding_source(path)
                .unwrap_or_else(|error| fail(&error));
            model
                .actions
                .retain(|action| exports.contains(&action.name));
            (model, None)
        } else if matches!(target.as_str(), "glossary" | "glossary-localized") {
            (load_model_config(path, config).0.into_model(), None)
        } else {
            let (model, source) = idealis_check::project::load_configurable_model_source(path)
                .unwrap_or_else(|error| fail(&error));
            if target == "rust" {
                configurable = Some(model.clone().into_model());
            }
            let model = if target == "rust" && config.is_none() {
                // `rust_configs` decides whether every config has the same
                // types; the declarations checked below are in all of them.
                model.into_model()
            } else {
                select_config(path, model, config).into_model()
            };
            (model, Some(source))
        };
        if let Some(range) = model.ranges.first()
            && matches!(
                target.as_str(),
                "rust" | "typescript" | "typescript-types" | "go" | "moonbit"
            )
        {
            fail(&format!(
                "range sort {}: {target} bindings have no type for integer atoms yet; generate schema or ir instead",
                range.name
            ));
        }
        if let Some(relation) = model.relations.iter().find(|relation| {
            matches!(&relation.shape, idealis_model::Shape::Binary { from, .. }
                if model.is_value(from))
        }) && matches!(
            target.as_str(),
            "rust" | "typescript" | "typescript-types" | "go" | "moonbit"
        ) {
            fail(&format!(
                "{}: {target} bindings have no type for a record key yet; generate schema or ir instead",
                relation.name
            ));
        }
        let text = match target.as_str() {
            "rust" => match (source.as_deref(), configurable.as_ref()) {
                (Some(source), Some(configurable)) => {
                    idealis_model::bindings::rust_configs(configurable, source, config)
                        .unwrap_or_else(|error| fail(&format!("{path}: {error}")))
                }
                (Some(source), None) => idealis_model::bindings::rust(&model, source),
                (None, _) => idealis_model::bindings::rust_api(&model),
            },
            "typescript" => idealis_model::bindings::typescript(&model),
            "typescript-types" => idealis_model::bindings::typescript_types(&model),
            "go" => idealis_model::bindings::go(&model, &model.name.to_lowercase()),
            "moonbit" => idealis_model::bindings::moonbit(&model),
            "schema" => {
                let schema: serde_json::Value =
                    serde_json::from_str(&idealis_model::bindings::json_schema(&model))
                        .expect("JSON");
                format!("{}\n", serde_json::to_string_pretty(&schema).expect("JSON"))
            }
            _ if public => fail(
                "--public supports rust, typescript, typescript-types, go, moonbit, and schema",
            ),
            // The kernel IR as JSON (plan 0108).
            "ir" => {
                let ir = idealis_check::ir::to_ir(&model).unwrap_or_else(|error| fail(&error));
                format!("{}\n", serde_json::to_string_pretty(&ir).expect("JSON"))
            }
            "states" => {
                let states = idealis_check::conform::reachable_states(&model)
                    .unwrap_or_else(|error| fail(&error));
                format!("{}\n", serde_json::to_string_pretty(&states).expect("JSON"))
            }
            "pbt-data-cases" => {
                let cases = idealis_check::conform::data_boundary_cases(&model)
                    .unwrap_or_else(|error| fail(&error));
                format!("{}\n", serde_json::to_string_pretty(&cases).expect("JSON"))
            }
            "pbt-data-typescript" => idealis_check::conform::data_boundary_typescript(&model)
                .unwrap_or_else(|error| fail(&error)),
            "pbt-cases" => {
                let cases = idealis_check::conform::boundary_cases(
                    &model,
                    idealis_check::Budget::default().states,
                )
                .unwrap_or_else(|error| fail(&error));
                format!("{}\n", serde_json::to_string_pretty(&cases).expect("JSON"))
            }
            "pbt-typescript" => idealis_check::conform::boundary_typescript(
                &model,
                idealis_check::Budget::default().states,
            )
            .unwrap_or_else(|error| fail(&error)),
            "pbt-go" => {
                idealis_check::conform::boundary_go(&model, idealis_check::Budget::default().states)
                    .unwrap_or_else(|error| fail(&error))
            }
            "glossary" => format!(
                "{}\n",
                serde_json::to_string_pretty(&model.entity_definitions).expect("JSON")
            ),
            "glossary-localized" => {
                use std::collections::BTreeMap;
                let mut glossary: BTreeMap<&str, BTreeMap<&str, &str>> = model
                    .entity_translations
                    .iter()
                    .map(|(name, translations)| {
                        (
                            name.as_str(),
                            translations
                                .iter()
                                .map(|(tag, text)| (tag.as_str(), text.as_str()))
                                .collect(),
                        )
                    })
                    .collect();
                for (name, description) in &model.entity_definitions {
                    glossary
                        .entry(name)
                        .or_default()
                        .insert("default", description);
                }
                format!(
                    "{}\n",
                    serde_json::to_string_pretty(&glossary).expect("JSON")
                )
            }
            _ => usage(),
        };
        print!("{text}");
        return;
    }
    let mut path = None;
    let mut selection = Selection::Auto;
    let mut only = None;
    let mut expectation = None;
    let mut budget = idealis_check::Budget::default();
    let mut sat_steps = None;
    let mut rest = arguments.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--checker" => {
                selection = match rest.next().map(String::as_str) {
                    Some("auto") => Selection::Auto,
                    Some("all") => Selection::All,
                    Some(name) => Selection::Named(name.to_owned()),
                    None => usage(),
                }
            }
            "--question" => only = Some(rest.next().cloned().unwrap_or_else(|| usage())),
            "--expect" => {
                if expectation.is_some() {
                    fail("--expect can be specified once");
                }
                let name = rest.next().map(String::as_str).unwrap_or_else(|| usage());
                let verdict = match name {
                    "holds" => Verdict::Holds,
                    "violated" => Verdict::Violated,
                    "reachable" => Verdict::Reachable,
                    "unreachable" => Verdict::Unreachable,
                    _ => fail("--expect needs holds, violated, reachable, or unreachable"),
                };
                expectation = Some((name, verdict));
            }
            "--max-states" => {
                budget.states = rest
                    .next()
                    .and_then(|limit| limit.parse().ok())
                    .unwrap_or_else(|| fail("invalid --max-states"));
            }
            "--sat-steps" if sat_steps.is_none() => {
                sat_steps = Some(
                    rest.next()
                        .and_then(|limit| limit.parse::<usize>().ok())
                        .filter(|&steps| steps > 0)
                        .unwrap_or_else(|| fail("invalid --sat-steps")),
                );
            }
            "--sat-steps" => fail("--sat-steps can be specified once"),
            _ if path.is_none() => path = Some(argument.clone()),
            _ => usage(),
        }
    }
    let path = path.unwrap_or_else(|| usage());
    if expectation.is_some() && only.is_none() {
        fail("--expect requires --question");
    }
    // Issue #248: a file with several models checks each, or the one
    // `--model` selects; every report then names its model.
    let names = idealis_check::project::model_names(&path).unwrap_or_else(|error| fail(&error));
    let several = names.len() > 1;
    let selected: Vec<Option<String>> = match &selected_model {
        Some(name) => vec![Some(name.clone())],
        None if several => {
            for (flag, given) in [
                ("--config", config.is_some()),
                ("--question", only.is_some()),
            ] {
                if given {
                    fail(&format!(
                        "{path}: the file has models {}; {flag} needs --model NAME",
                        names.join(", ")
                    ));
                }
            }
            names.iter().cloned().map(Some).collect()
        }
        None => vec![None],
    };
    let mut models: Vec<(Option<String>, Option<String>, idealis_model::Model)> = Vec::new();
    for name in selected {
        idealis_check::project::select_model(name.as_deref());
        let (model, omitted) = load_model_any(&path);
        if !omitted.is_empty() {
            for part in omitted {
                eprintln!("omitted by the adapter: {} ({})", part.name, part.reason);
            }
            fail("checking requires a complete model; the IR has adapter omissions");
        }
        for var in idealis_model::uninitialized_vars(&model) {
            eprintln!(
                "{path}: warning: init does not mention var {var}, so it starts at any value of its type"
            );
        }
        let name = name.filter(|_| several);
        // Plan 0166: a model with configs is checked in each, or in the one
        // `--config` selects; every report then names its config.
        if model.configs.is_empty() || config.is_some() {
            let configured = select_config(&path, model, config).into_model();
            models.push((name, config.map(str::to_owned), configured));
        } else {
            for config in model.config_names() {
                let configured = model.configured(config).expect("declared config");
                models.push((
                    name.clone(),
                    Some(config.to_owned()),
                    configured.into_model(),
                ));
            }
        }
    }
    let mut reports = Vec::new();
    let mut owners = Vec::new();
    for (index, (model_name, name, model)) in models.iter().enumerate() {
        let mut model = model.clone();
        if let Some(steps) = sat_steps {
            model.scope.steps = Some(steps);
        }
        let questions: Vec<String> = match &only {
            Some(question) => vec![question.clone()],
            None => idealis_check::questions(&model)
                .into_iter()
                .map(|question| question.name)
                .collect(),
        };
        for question in questions {
            match idealis_check::check(&model, &question, &selection, budget) {
                Ok(mut report) => {
                    report.model = model_name.clone();
                    report.config = name.clone();
                    reports.push(report);
                    owners.push(index);
                }
                // A property the model does not check, which the chosen
                // checkers cannot answer either, does not decide the run
                // (#283, #304): it is reported without answers, with the
                // checkers that cannot answer it. Asked with `--question`,
                // it stays an error.
                Err(idealis_check::Error::UnsupportedSkipped(question, reasons, reason))
                    if only.is_none() =>
                {
                    let report = idealis_check::Report {
                        model: model_name.clone(),
                        question,
                        config: name.clone(),
                        answers: Vec::new(),
                        disagreement: false,
                        unsupported: reasons
                            .into_iter()
                            .map(|(checker, reason)| idealis_check::UnsupportedChecker {
                                checker,
                                reason,
                            })
                            .collect(),
                    };
                    eprintln!("{}: not checked: {reason}", label(&report));
                    reports.push(report);
                    owners.push(index);
                }
                Err(error) => fail(&error.to_string()),
            }
        }
    }
    println!("{}", serde_json::to_string_pretty(&reports).expect("JSON"));
    if reports.iter().any(|report| report.disagreement) {
        std::process::exit(1);
    }
    // #283: a question a config skips is not answered, like one that was not
    // asked. A run where every question was skipped answered nothing, which
    // is not a pass: it ends as a run without a definite result.
    if !reports.is_empty() && reports.iter().all(idealis_check::Report::skipped) {
        for report in &reports {
            let reason = report.answers[0].detail.as_deref().unwrap_or_default();
            eprintln!("{}: not checked: {reason}", label(report));
        }
        eprintln!("nothing was checked");
        std::process::exit(3);
    }
    if let Some((name, expected)) = expectation {
        for report in reports.iter().filter(|report| !report.skipped()) {
            enforce_expectation(report, name, expected.clone());
        }
        return;
    }
    // Plan 0164: every property expects its `expect` or the default verdict
    // for its kind; a definite answer against it fails the run (1). A checker
    // error (2) or a property with no definite answer (3) does not pass
    // either, as with `--expect`.
    let mut failed = false;
    let mut errors = Vec::new();
    let mut incomplete = Vec::new();
    for (report, &owner) in reports.iter().zip(&owners) {
        let Some(expected) = models[owner].2.expected(&report.question) else {
            continue;
        };
        let question = label(report);
        for answer in report
            .answers
            .iter()
            .filter(|a| a.verdict == Verdict::Error)
        {
            errors.push(format!("{question}: checker {} failed", answer.checker));
        }
        if !report.answers.iter().any(|a| a.definite()) {
            incomplete.push(format!(
                "{question}: no definitive {} result{}",
                expected.as_str(),
                reasons(report)
            ));
        }
        for answer in report.answers.iter().filter(|a| a.definite()) {
            if answer.verdict.as_str() != expected.as_str() {
                eprintln!(
                    "{}: expected {}, checker {} returned {}",
                    question,
                    expected.as_str(),
                    answer.checker,
                    answer.verdict.as_str()
                );
                failed = true;
            }
        }
    }
    for message in errors.iter().chain(&incomplete) {
        eprintln!("{message}");
    }
    if failed {
        std::process::exit(1);
    }
    if !errors.is_empty() {
        std::process::exit(2);
    }
    if !incomplete.is_empty() {
        std::process::exit(3);
    }
}

/// A question, prefixed with its model when the file has several and with
/// its config when the model has configs.
fn label(report: &idealis_check::Report) -> String {
    let mut label = String::new();
    for prefix in [&report.model, &report.config].into_iter().flatten() {
        label.push_str(prefix);
        label.push_str(": ");
    }
    label.push_str(&report.question);
    label
}

/// Why no checker decided a question, for the end of a message.
fn reasons(report: &idealis_check::Report) -> String {
    let mut reasons: Vec<String> = Vec::new();
    for reason in report.answers.iter().flat_map(|answer| &answer.diagnostics) {
        let reason = reason.to_string();
        if !reasons.contains(&reason) {
            reasons.push(reason);
        }
    }
    if reasons.is_empty() {
        String::new()
    } else {
        format!(": {}", reasons.join("; "))
    }
}

fn enforce_expectation(report: &idealis_check::Report, name: &str, expected: Verdict) {
    let question = label(report);
    if let Some(failed) = report.answers.iter().find(|a| a.verdict == Verdict::Error) {
        fail(&format!("{question}: checker {} failed", failed.checker));
    }
    let mut matched = false;
    for answer in report.answers.iter().filter(|a| a.definite()) {
        if answer.verdict != expected {
            eprintln!(
                "{question}: checker {} did not return {name}",
                answer.checker
            );
            std::process::exit(1);
        }
        matched = true;
    }
    if !matched {
        eprintln!("{question}: no definitive {name} result{}", reasons(report));
        std::process::exit(3);
    }
}

fn check_refinements(path: &str, flags: &[String]) {
    let mut selected = None;
    let mut budget = None;
    let mut flags = flags.iter().map(String::as_str);
    while let Some(flag) = flags.next() {
        let value = flags.next().unwrap_or_else(|| usage());
        match flag {
            "--type" if selected.is_none() => selected = Some(value),
            "--max-work" if budget.is_none() => {
                budget = Some(value.parse().unwrap_or_else(|_| fail("invalid --max-work")));
            }
            _ => usage(),
        }
    }
    let budget = budget.unwrap_or(idealis_check::refinements::DEFAULT_WORK);
    let report = if path.ends_with(".json") && !idealis_check::project::is_manifest(path) {
        let (model, _) = load_model(path);
        // Adapter omissions apply to properties. Record declarations are validated on import.
        idealis_check::refinements::check(&model, selected, budget)
    } else {
        idealis_check::project::check_refinements(path, selected, budget)
    }
    .unwrap_or_else(|error| fail(&error));
    println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
    let code = report.exit_code();
    if code != 0 {
        std::process::exit(code);
    }
}

fn warn_on_long_text(path: &str, source: &str) {
    let warnings = idealis_check::project::text_warnings(std::path::Path::new(path), source)
        .unwrap_or_else(|error| fail(&error));
    for warning in warnings {
        eprintln!("{warning}");
    }
}

/// Load a model for a command that does not take `--config`: a model with
/// configs is refused (plan 0166).
fn load_model(path: &str) -> (idealis_model::CheckedModel, Vec<idealis_check::ir::Omitted>) {
    let (model, omitted) = load_model_any(path);
    if !model.configs.is_empty() {
        fail(&idealis_check::project::with_configs(path, &model));
    }
    (model, omitted)
}

/// Load a model, keeping its configs.
fn load_model_any(path: &str) -> (idealis_model::CheckedModel, Vec<idealis_check::ir::Omitted>) {
    if path.ends_with(".json") && !idealis_check::project::is_manifest(path) {
        let source = idealis_check::project::load_source(path).unwrap_or_else(|error| fail(&error));
        let (model, omitted) =
            idealis_check::ir::parse_checked(&source).unwrap_or_else(|error| fail(&error));
        if let Some(name) = idealis_check::project::selected_model()
            && model.name != name
        {
            fail(&idealis_check::project::unknown_model(
                path,
                &name,
                std::slice::from_ref(&model.name),
            ));
        }
        (model, omitted)
    } else {
        let (model, _) = idealis_check::project::load_configurable_model_source(path)
            .unwrap_or_else(|error| fail(&error));
        (model, Vec::new())
    }
}

/// Load one configuration of a model: the one `--config` names, or the
/// model itself when it has no configs.
fn load_model_config(
    path: &str,
    config: Option<&str>,
) -> (idealis_model::CheckedModel, Vec<idealis_check::ir::Omitted>) {
    let (model, omitted) = load_model_any(path);
    (select_config(path, model, config), omitted)
}

fn select_config(
    path: &str,
    model: idealis_model::CheckedModel,
    config: Option<&str>,
) -> idealis_model::CheckedModel {
    let names = model.config_names().collect::<Vec<_>>().join(", ");
    match config {
        None if names.is_empty() => model,
        None => fail(&format!(
            "{path}: model {} has configs {names}; choose one with --config NAME",
            model.name
        )),
        Some(name) => model.configured(name).unwrap_or_else(|| {
            fail(&if names.is_empty() {
                format!(
                    "{path}: no config {name}; model {} has no configs",
                    model.name
                )
            } else {
                format!(
                    "{path}: no config {name}; model {} has configs {names}",
                    model.name
                )
            })
        }),
    }
}

fn validate_request(model: &str, path: &str, config: Option<&str>) {
    use serde::Deserialize;
    use serde_json::Value;

    fn present_command<'de, D: serde::Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Value>, D::Error> {
        Value::deserialize(deserializer).map(Some)
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        config: Value,
        initial: Value,
        #[serde(default)]
        prefix: Vec<Value>,
        #[serde(default, deserialize_with = "present_command")]
        command: Option<Value>,
        #[serde(default)]
        derive: Vec<String>,
    }

    let (model, omitted) = load_model_config(model, config);
    if !omitted.is_empty() {
        fail("validate requires a complete model; the IR has adapter omissions");
    }
    let request: Request = read_request(path);
    let validator =
        idealis_check::conform::Validator::new(&model).unwrap_or_else(|error| fail(&error));
    let mut session = validator
        .start(&request.config, &request.initial)
        .unwrap_or_else(|error| fail(&error.to_string()));
    for command in &request.prefix {
        session
            .replay(command)
            .unwrap_or_else(|error| fail(&error.to_string()));
    }
    let response = match request.command {
        Some(command) if request.derive.is_empty() => session
            .validate(&command)
            .map(|state| serde_json::json!({ "state": state })),
        Some(command) => session.validate_with_derivations(&command, &request.derive),
        None if request.derive.is_empty() => Ok(serde_json::json!({ "state": session.snapshot() })),
        None => session
            .snapshot_derivations(&request.derive)
            .map(|derived| serde_json::json!({ "state": session.snapshot(), "derived": derived })),
    }
    .unwrap_or_else(|error| fail(&error.to_string()));
    println!("{response}");
}

fn read_request<T: serde::de::DeserializeOwned>(path: &str) -> T {
    let read = if path == "-" {
        serde_json::from_reader(std::io::stdin().lock())
    } else {
        let file = std::fs::File::open(path).unwrap_or_else(|error| fail(&error.to_string()));
        serde_json::from_reader(std::io::BufReader::new(file))
    };
    read.unwrap_or_else(|error| fail(&error.to_string()))
}

#[derive(Default)]
struct SearchLimits<'a> {
    states: Option<usize>,
    arguments: Option<u64>,
    selected: Option<&'a str>,
    flag_set: bool,
}

impl SearchLimits<'_> {
    fn budget(&self) -> idealis_model::reference::SearchBudget {
        let states = self
            .states
            .unwrap_or_else(|| idealis_check::Budget::default().states);
        let mut budget = idealis_model::reference::SearchBudget::for_states(states);
        if let Some(arguments) = self.arguments {
            budget.arguments = arguments;
        }
        budget
    }
}

fn search_limits<'a>(flags: &'a [String], selector: Option<&str>) -> SearchLimits<'a> {
    parse_search_limits(flags, selector, None)
}

fn parse_search_limits<'a>(
    flags: &'a [String],
    selector: Option<&str>,
    toggle: Option<&str>,
) -> SearchLimits<'a> {
    let mut limits = SearchLimits::default();
    let mut flags = flags.iter().map(String::as_str);
    while let Some(flag) = flags.next() {
        if Some(flag) == toggle && !limits.flag_set {
            limits.flag_set = true;
            continue;
        }
        let value = flags.next().unwrap_or_else(|| usage());
        match flag {
            "--max-states" if limits.states.is_none() => {
                limits.states = Some(
                    value
                        .parse()
                        .unwrap_or_else(|_| fail("invalid --max-states")),
                );
            }
            "--max-arguments" if limits.arguments.is_none() => {
                limits.arguments = Some(
                    value
                        .parse()
                        .unwrap_or_else(|_| fail("invalid --max-arguments")),
                );
            }
            flag if Some(flag) == selector && limits.selected.is_none() => {
                limits.selected = Some(value);
            }
            _ => usage(),
        }
    }
    limits
}

fn deadlock(args: &[String], config: Option<&str>) {
    let Some((path, flags)) = args.split_first() else {
        usage();
    };
    use idealis_model::reference::DeadlockMode;
    let limits = parse_search_limits(flags, Some("--unless"), Some("--ignore-stutter"));
    let (model, omitted) = load_model_config(path, config);
    if !omitted.is_empty() {
        fail("deadlock requires a complete model; the IR has adapter omissions");
    }
    // A property the model does not check takes no part in the search
    // (#283, #304); the deadlock property `--unless` names is kept.
    let model = model.asking(limits.selected.unwrap_or(idealis_model::DECLARATIONS));
    let mode = if limits.flag_set {
        DeadlockMode::IgnoreStutter
    } else {
        DeadlockMode::Guards
    };
    let report = idealis_check::conform::deadlock_witness_with_mode(
        &model,
        limits.selected,
        limits.budget(),
        mode,
    )
    .unwrap_or_else(|error| fail(&error));
    println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
    match report["verdict"].as_str() {
        Some("unreachable") => (),
        Some("reachable") => std::process::exit(1),
        _ => std::process::exit(3),
    }
}

/// A behavior with alternatives (#275) is not a step; a command that takes
/// a step's name says which alternatives to name instead.
fn refuse_alternatives(path: &str, action: &str) {
    if let Some(message) = idealis_check::project::alternatives_message(path, action) {
        fail(&message);
    }
}

fn dead_code(args: &[String], config: Option<&str>) {
    use idealis_model::reference::Outcome;
    let Some((path, flags)) = args.split_first() else {
        usage();
    };
    let limits = search_limits(flags, Some("--instances"));
    if let Some(action) = limits.selected {
        refuse_alternatives(path, action);
    }
    let budget = limits.budget();
    let (model, omitted) = load_model_config(path, config);
    if !omitted.is_empty() {
        fail("dead-code requires a complete model; the IR has adapter omissions");
    }
    // A property the model does not check takes no part in the search (#283, #304).
    let model = model.asking(idealis_model::DECLARATIONS);
    let (report, instances) = match limits.selected {
        Some(action) => {
            let (report, instances) = idealis_model::reference::analyze_instances_with_budget(
                &model,
                action,
                budget,
                model.limits.get(idealis_model::Limit::Instances),
            )
            .unwrap_or_else(|error| fail(&error));
            (report, Some(instances))
        }
        None => (
            idealis_model::reference::analyze_actions_with_budget(&model, budget),
            None,
        ),
    };
    let coverage = match report.scope {
        Outcome::Holds => "complete",
        Outcome::Empty => "empty",
        _ => "unknown",
    };
    let diagnostics = idealis_check::reference_diagnostics(report.scope, report.stop.as_ref());
    let status = |enabled| match enabled {
        Some(true) => "reachable",
        Some(false) => "unreachable",
        None if report.scope == Outcome::Empty => "empty",
        None => "unknown",
    };
    let mut found_dead = report
        .enabled
        .iter()
        .any(|(_, enabled)| *enabled == Some(false));
    let actions: Vec<_> = report
        .enabled
        .into_iter()
        .map(|(name, enabled)| serde_json::json!({ "name": name, "status": status(enabled) }))
        .collect();
    let mut output = serde_json::json!({ "coverage": coverage, "actions": actions });
    if let Some(instances) = instances {
        found_dead |= instances
            .iter()
            .any(|instance| instance.enabled == Some(false));
        output["instances"] = serde_json::json!(instances.into_iter().map(|instance| {
            serde_json::json!({
                "action": instance.call.action,
                "args": idealis_check::conform::arguments(&model, &instance.call.action, &instance.call.args).collect::<serde_json::Map<_, _>>(),
                "status": status(instance.enabled),
            })
        }).collect::<Vec<_>>());
    }
    if !diagnostics.is_empty() {
        output["diagnostics"] = serde_json::json!(diagnostics);
    }
    println!("{}", serde_json::to_string_pretty(&output).expect("JSON"));
    if coverage != "complete" {
        std::process::exit(3);
    }
    if found_dead {
        std::process::exit(1);
    }
}

/// `idealis-check limits`: what `--limit` may change.
fn limits_table(limits: &idealis_model::Limits) -> String {
    let mut table = format!("{:<10} {:>10} {:>10}  limits\n", "name", "value", "most");
    for allowed in &idealis_model::LIMITS {
        table += &format!(
            "{:<10} {:>10} {:>10}  {}\n",
            allowed.name,
            limits.get(allowed.limit),
            allowed.most,
            allowed.about
        );
    }
    table
}

const USAGE: &str = "Usage:
  idealis-check <model> [--checker auto|reference|explicit|sat|rprob|all] [--question NAME] [--max-states N] [--sat-steps N]
         [--expect holds|violated|reachable|unreachable] [--config NAME] [--model NAME]
  idealis-check limits   # the sizes that --limit NAME=NUMBER changes, with their values
  idealis-check capabilities <model> [--config NAME]
  idealis-check explain <model> [--format text|json] [--max-states N]
  idealis-check refinements <model> [--type NAME] [--max-work N]
  idealis-check generate <model> <target> [--config NAME]
  idealis-check generate <project> rust|typescript|typescript-types|go|moonbit|schema --public
  idealis-check generate <model> source-view|dictionary --spec <FILE.spec.ideal>
  idealis-check contracts <model.project.ideal> [--max-states N] [--max-arguments N]
  idealis-check dead-code <model> [--instances ACTION] [--max-states N] [--max-arguments N] [--config NAME]
  idealis-check coverage <model> [--instances] [--branch-map PATH] [--max-states N] [--max-arguments N]
  idealis-check deadlock <model> [--unless REACHABLE] [--ignore-stutter] [--max-states N] [--max-arguments N] [--config NAME]
  idealis-check mutate <model> [--list] [--checker NAME] [--max-states N] [--min-score X] [--config NAME]
  idealis-check refines <detailed> <abstract> [--max-states N] [--config NAME] [--abstract-config NAME]
  idealis-check inductive <model> [--max-work N] [--config NAME]
  idealis-check branches <model> <action> [--branch-map PATH] [--max-states N] [--max-arguments N]
  idealis-check witness <model> <question> [--checker rprob] [--args JSON] [--max-states N] [--max-arguments N] [--states] [--config NAME]
  idealis-check witness-step <model> <action> <predicate> [--max-states N] [--max-arguments N] [--states] [--config NAME]
  idealis-check observation-pair <model> <request.json|-> [--max-states N] [--states] [--config NAME]
  idealis-check lean-oracle <model> <file.lean> [--max-states N]
  idealis-check validate <model> <request.json|-> [--config NAME]
  idealis-check record-itf <source-label> <recording.json|->
  idealis-check replay-itf <model> <trace.itf.json|->
  idealis-check checker-request <model> <question> [--max-states N]
  idealis-check checker-verify <request.json> <reply.json|->
  idealis-check spec-compile <FILE.spec.ideal>
  idealis-check spec-index <FILE.spec.ideal> [ID] [--root DIR]
  idealis-check outline <model.ideal>   # files, specification, dictionary and wired instances of a model
  idealis-check spec-imports <FILE.spec.ideal>
  idealis-check spec-check <FILE.spec.ideal|spec.json> [--root DIR] [--max-states N] [--require-integration]
  idealis-check law-check <FILE.spec.ideal|spec.json> [--law ID] [--root DIR] [--max-states N] [--require-calibration]
  idealis-check text-lint <file.ideal>...
  idealis-check traceability <FILE.spec.ideal|spec.json> (--rule ID | --check MODEL CHECK)
         [--root DIR] [--document PATH] [--max-states N]
  idealis-check impact <model> <state> [--spec SPEC.ideal|SPEC.json [--root DIR]]
  idealis-check upgrade <model.ideal> [--indent]   # print a model in the settled grammar: braces around models, entity for sig, data for record
  idealis-check fmt [--check] <file.ideal>... | -          # indent by brackets, two spaces a level; --check lists files it would change

Model inputs: .ideal source or composition,
              or JSON IR (except for generate).
Configs: a model with config blocks is checked in every config; --config NAME selects one. capabilities,
         witness, witness-step, dead-code, deadlock, generate, validate and observation-pair need --config for such a model; other commands refuse it.
         A config with checks { … } checks only those properties; the others report skipped, which is never a pass.
Models: a file with several model blocks is checked model by model, and each report names its model; --model NAME
        selects one. With several models, --config and --question need --model, and the other commands that read
        a model need it too. text-lint, spec-*, traceability, law-check, component, checker-verify and record-itf
        refuse --model.
Limits: every command that reads a model takes --limit NAME=NUMBER[,NAME=NUMBER…], and again for more. A refusal
        that a limit causes ends with the one that allows the model. A larger limit takes more time and memory.
Generation targets: rust, typescript, typescript-types, go, moonbit, ir, source-view, schema, states, glossary, glossary-localized, dictionary,
                    pbt-cases, pbt-typescript, pbt-go, pbt-data-cases, pbt-data-typescript, branch-map";

fn explain(path: &str, flags: &[String]) {
    let mut json = false;
    let mut max_states = 100_000;
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        match (flag.as_str(), flags.next().map(String::as_str)) {
            ("--format", Some("json")) => json = true,
            ("--format", Some("text")) => json = false,
            ("--max-states", Some(value)) => {
                max_states = value
                    .parse()
                    .unwrap_or_else(|_| fail("--max-states needs a number"));
            }
            _ => usage(),
        }
    }
    let search = idealis_check::explain::explain_search(path, max_states);
    let explanations = search.explanations;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&explanations).expect("JSON")
        );
    } else if let Some(reason) = &search.incomplete {
        println!("Incomplete: {reason}. The model is not shown to be free of errors.");
    } else {
        print!("{}", idealis_check::explain::render_text(&explanations));
    }
    if !explanations.is_empty() {
        std::process::exit(1);
    }
    if let Some(reason) = search.incomplete {
        if json {
            eprintln!("incomplete: {reason}");
        }
        std::process::exit(3);
    }
}

fn usage() -> ! {
    fail(USAGE)
}

fn fail(message: &str) -> ! {
    eprintln!("{message}");
    std::process::exit(2);
}

/// `mutate <model> [--checker NAME] [--max-states N] [--min-score X]`:
/// mutants of the model judged by its own properties. Exits 2 when the
/// model fails its properties or names an unknown checker, 3 when the model
/// has no definite answer for them, 1 when the score is below `--min-score`.
fn mutate(args: &[String], config: Option<&str>) {
    let Some((path, flags)) = args.split_first() else {
        usage();
    };
    let mut selection = Selection::Auto;
    let mut budget = idealis_check::Budget::default();
    let mut minimum = None;
    let mut list = false;
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        if flag == "--list" {
            list = true;
            continue;
        }
        let value = flags.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--checker" => {
                selection = match value.as_str() {
                    "auto" => Selection::Auto,
                    "all" => Selection::All,
                    name => Selection::Named(name.to_owned()),
                }
            }
            "--max-states" => {
                budget.states = value
                    .parse()
                    .unwrap_or_else(|_| fail("invalid --max-states"));
            }
            "--min-score" => {
                minimum = Some(
                    value
                        .parse::<f64>()
                        .ok()
                        .filter(|score| (0.0..=1.0).contains(score))
                        .unwrap_or_else(|| fail("--min-score needs a number from 0 to 1")),
                );
            }
            _ => usage(),
        }
    }
    // #371: a misspelt checker is a usage error, as in a plain run, not a
    // model that fails its properties.
    if let Selection::Named(name) = &selection
        && !idealis_check::checkers()
            .iter()
            .any(|checker| checker.name() == name.as_str())
    {
        fail(&idealis_check::Error::NoChecker(name.clone()).to_string());
    }
    let (model, omitted) = load_model_config(path, config);
    if !omitted.is_empty() {
        fail("mutate requires a complete model; the IR has adapter omissions");
    }
    // #316: the ids alone, for a caller that judges the mutants itself,
    // such as a Rust test running conform on each.
    if list {
        let ids: Vec<String> = idealis_check::mutate::mutants(&model)
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        println!("{}", serde_json::to_string_pretty(&ids).expect("JSON"));
        return;
    }
    let report = idealis_check::mutate::mutate(&model, &selection, budget);
    println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
    let baseline = report.baseline.as_deref().unwrap_or_default();
    match report.status {
        idealis_check::mutate::Status::Completed => {}
        idealis_check::mutate::Status::BaselineFailed => {
            eprintln!("{path}: the model does not meet its own properties: {baseline}");
            std::process::exit(2);
        }
        idealis_check::mutate::Status::BaselineUnknown => {
            eprintln!(
                "{path}: the model has no definite answer for its own properties: {baseline}"
            );
            std::process::exit(3);
        }
    }
    if let Some(minimum) = minimum
        && report.score.unwrap_or(0.0) < minimum
    {
        eprintln!(
            "{path}: mutation score {} is below {minimum}",
            report
                .score
                .map_or("none".to_owned(), |score| score.to_string())
        );
        std::process::exit(1);
    }
}

/// `refines <detailed> <abstract> [--max-states N] [--abstract-config NAME]`:
/// whether every step of the detailed model is an abstract step or a
/// stutter, seen through the abstract variables, and gives the result the
/// abstract behavior of its name gives. `--config` selects the
/// detailed model's config; the abstract configuration is the one with the
/// same values. Exits 1 on a violation, 2 when there is no answer.
fn refines(args: &[String], config: Option<&str>) {
    let [detailed, abstract_path, flags @ ..] = args else {
        usage();
    };
    let mut max_states = 1_000_000;
    let mut abstract_config = None;
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        let value = flags.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--max-states" => {
                max_states = value
                    .parse()
                    .unwrap_or_else(|_| fail("invalid --max-states"));
            }
            "--abstract-config" => abstract_config = Some(value.as_str()),
            _ => usage(),
        }
    }
    let (concrete, omitted) = load_model_config(detailed, config);
    let (abstract_model, abstract_omitted) = load_model_any(abstract_path);
    if !omitted.is_empty() || !abstract_omitted.is_empty() {
        fail("refines requires complete models; the IR has adapter omissions");
    }
    // Without --abstract-config every abstract configuration is a
    // candidate, and the one with the detailed values is used.
    let abstract_model = match abstract_config {
        Some(_) => select_config(abstract_path, abstract_model, abstract_config),
        None => abstract_model,
    };
    let report = idealis_check::conform::refines(&concrete, &abstract_model, max_states);
    println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
    match report.status {
        idealis_check::conform::RefineStatus::Refined => {}
        idealis_check::conform::RefineStatus::Violated => std::process::exit(1),
        _ => std::process::exit(2),
    }
}

/// `inductive <model> [--max-work N]`: whether each invariant is inductive
/// over unbounded integers. Without `--config`, a model with configs is
/// checked for every value of its rels at once. Exits 0 when every
/// invariant is inductive, alone or with lemmas, 1 on a confirmed CTI, 2 otherwise.
fn inductive(args: &[String], config: Option<&str>) {
    let Some((path, flags)) = args.split_first() else {
        usage();
    };
    let mut work = idealis_check::inductive::DEFAULT_WORK;
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        let value = flags.next().unwrap_or_else(|| usage());
        match flag.as_str() {
            "--max-work" => {
                work = value.parse().unwrap_or_else(|_| fail("invalid --max-work"));
            }
            _ => usage(),
        }
    }
    let (model, omitted) = load_model_any(path);
    if !omitted.is_empty() {
        fail("inductive requires a complete model; the IR has adapter omissions");
    }
    // Without --config the rels stay free: one answer for every config.
    let model = match config {
        Some(_) => select_config(path, model, config),
        None => model,
    };
    let report = idealis_check::inductive::inductive(&model, work);
    println!("{}", serde_json::to_string_pretty(&report).expect("JSON"));
    match report.status {
        idealis_check::inductive::Answer::Inductive
        | idealis_check::inductive::Answer::Strengthened => {}
        idealis_check::inductive::Answer::NotInductive => std::process::exit(1),
        _ => std::process::exit(2),
    }
}
