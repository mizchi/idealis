// Models that existing TLA+ and Quint specifications need without changing
// their shape (plan 0166, PR 1): sets of values, record literals of an
// imported record, relations pinned atom by atom, and enum members shared
// by two enums.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn directory(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("model-gaps-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn write(name: &str, source: &str) -> PathBuf {
    let path = directory(name).join("model.ideal");
    std::fs::write(&path, source).unwrap();
    path
}

/// Runs the binary, killing it after `limit`.
fn run_within(args: &[&str], limit: Duration) -> (Option<i32>, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_idealis-check"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if start.elapsed() > limit {
            child.kill().unwrap();
            panic!("{args:?} did not finish within {limit:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

fn run(args: &[&str]) -> (Option<i32>, String, String) {
    run_within(args, Duration::from_secs(120))
}

/// Every checker's verdict on one question; unsupported answers carry
/// their reason.
fn answers(stdout: &str, question: &str) -> Vec<(String, String)> {
    let report: serde_json::Value = serde_json::from_str(stdout).unwrap();
    let entry = report
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["question"] == question)
        .unwrap_or_else(|| panic!("no {question} in {stdout}"));
    let mut out: Vec<(String, String)> = entry["answers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|answer| {
            (
                answer["checker"].as_str().unwrap().to_owned(),
                answer["verdict"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    out.extend(
        entry["unsupported"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|answer| {
                (
                    answer["checker"].as_str().unwrap().to_owned(),
                    format!("unsupported: {}", answer["reason"].as_str().unwrap()),
                )
            }),
    );
    out.sort();
    out
}

/// Runs every checker and asserts that reference and explicit give each
/// question its expected verdict, and that no other checker disagrees.
fn assert_verdicts(path: &Path, expected: &[(&str, &str)]) -> String {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    for (question, verdict) in expected {
        let answers = answers(&stdout, question);
        for checker in ["reference", "explicit"] {
            assert!(
                answers.contains(&(checker.to_owned(), (*verdict).to_owned())),
                "{question}: {checker} should be {verdict}: {answers:?}"
            );
        }
        for (checker, answer) in &answers {
            assert!(
                answer == verdict || answer.starts_with("unsupported: "),
                "{question}: {checker} answered {answer}, not {verdict}"
            );
        }
    }
    stdout
}

fn parse_error(path: &Path) -> String {
    let (code, stdout, stderr) = run(&[path.to_str().unwrap()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    stderr
}

// 1. Sets of values.

#[test]
fn a_set_of_variant_values_is_a_state_variable() {
    let path = write(
        "variant-set",
        "model Keys {\n\
         variant Key = ImpKey | Imp(Nat)\n\
         var items: set Key\n\
         init { no items }\n\
         behavior add(n: Nat) { update { items = items + Imp(n) } }\n\
         behavior drop(n: Nat) { guard { Imp(n) in items } update { items = items - Imp(n) } }\n\
         invariant Few { #items <= 3 }\n\
         invariant NeverTwo expect violated { #items < 2 }\n\
         invariant NoPlainKey { ImpKey() not in items }\n\
         reachable BothHigh { Imp(1) in items and Imp(2) in items }\n\
         reachable AllThree { #items = 3 }\n\
         scope Int = 0..2\n}\n",
    );
    let stdout = assert_verdicts(
        &path,
        &[
            ("Few", "holds"),
            ("NeverTwo", "violated"),
            ("NoPlainKey", "holds"),
            ("BothHigh", "reachable"),
            ("AllThree", "reachable"),
        ],
    );
    let answers = answers(&stdout, "BothHigh");
    assert!(
        answers.contains(&("rprob".into(), "reachable".into())),
        "{answers:?}"
    );
    assert!(
        answers.contains(&(
            "sat".into(),
            "unsupported: sequences and payload variants have no Alloy lowering".into()
        )),
        "{answers:?}"
    );
}

/// `model` with `declaration` added inside its closing brace.
fn with_declaration(model: &str, declaration: &str) -> String {
    let close = model.rfind('}').unwrap();
    format!("{}{declaration}\n{}", &model[..close], &model[close..])
}

// Issue #243: a payload computed from state, added to a stored set.
const PAYLOAD_FROM_STATE: &str = "model RprobVariantPayloadSet {\n\
     variant Key = ImpKey | Imp(Nat)\n\
     var items: set Key\n\
     var attempts: one Nat\n\
     init { no items, attempts = 0 }\n\
     behavior send() {\n\
       guard { attempts < 2 }\n\
       update {\n\
         attempts = attempts + 1\n\
         items = items + Imp(attempts + 1)\n\
       }\n\
     }\n\
     invariant NoDoubleCount expect violated { #items <= 1 }\n\
     reachable Both { Imp(1) in items and Imp(2) in items }\n\
     reachable Zero expect unreachable { Imp(0) in items }\n\
     scope Int = 0..3\n}\n";

#[test]
fn rprob_adds_a_variant_payload_computed_from_state_to_a_set() {
    let path = write("variant-payload-state", PAYLOAD_FROM_STATE);
    let stdout = assert_verdicts(
        &path,
        &[
            ("NoDoubleCount", "violated"),
            ("Both", "reachable"),
            ("Zero", "unreachable"),
        ],
    );
    for (question, verdict) in [
        ("NoDoubleCount", "violated"),
        ("Both", "reachable"),
        ("Zero", "unreachable"),
    ] {
        assert!(
            answers(&stdout, question).contains(&("rprob".into(), verdict.into())),
            "{question}: {stdout}"
        );
    }
}

#[test]
fn rprob_reports_a_computed_payload_that_leaves_the_integer_scope() {
    // attempts = 1 adds Imp(3), outside 0..2. Every checker finds the
    // in-scope Imp(2) and leaves the bound that needs the exit unanswered.
    let path = write(
        "variant-payload-exit",
        &PAYLOAD_FROM_STATE
            .replace("Imp(attempts + 1)", "Imp(attempts + 2)")
            .replace("scope Int = 0..3", "scope Int = 0..2")
            .replace(
                "reachable Both { Imp(1) in items and Imp(2) in items }",
                "reachable Two { Imp(2) in items }",
            ),
    );
    let (_, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "all"]);
    let two = answers(&stdout, "Two");
    let bound = answers(&stdout, "NoDoubleCount");
    for checker in ["reference", "explicit", "rprob"] {
        assert!(
            two.contains(&(checker.into(), "reachable".into())),
            "{checker}: {two:?}\n{stderr}"
        );
        assert!(
            bound.contains(&(checker.into(), "unknown".into())),
            "{checker}: {bound:?}"
        );
    }
}

const RECORD_FROM_STATE: &str = "model Tagged {\n\
     enum Color = Red | Blue\n\
     data Entry = { color: Color, n: Nat }\n\
     var entries: set Entry\n\
     var count: one Nat\n\
     init { no entries, count = 0 }\n\
     behavior add(c: Color) {\n\
       guard { count < 2 }\n\
       update {\n\
         count = count + 1\n\
         entries = entries + Entry { color: c, n: count + 1 }\n\
       }\n\
     }\n\
     reachable Two { Entry { color: Red, n: 1 } in entries and Entry { color: Blue, n: 2 } in entries }\n\
     reachable NoZero expect unreachable { Entry { color: Red, n: 0 } in entries }\n\
     scope Int = 0..2\n}\n";

#[test]
fn rprob_adds_a_record_field_computed_from_state_to_a_set() {
    let path = write("record-field-state", RECORD_FROM_STATE);
    let stdout = assert_verdicts(&path, &[("Two", "reachable"), ("NoZero", "unreachable")]);
    for (question, verdict) in [("Two", "reachable"), ("NoZero", "unreachable")] {
        assert!(
            answers(&stdout, question).contains(&("rprob".into(), verdict.into())),
            "{question}: {stdout}"
        );
    }
    // A computed field that is only read is declined with its own reason.
    let path = write(
        "record-field-read",
        &with_declaration(
            RECORD_FROM_STATE,
            "reachable Ahead expect unreachable { Entry { color: Red, n: count + 1 } in entries }",
        ),
    );
    let stdout = assert_verdicts(&path, &[("Ahead", "unreachable")]);
    assert!(
        answers(&stdout, "Ahead").contains(&(
            "rprob".into(),
            "unsupported: a computed Entry.n is supported only in a value an assignment stores"
                .into()
        )),
        "{stdout}"
    );
}

#[test]
fn rprob_declines_a_computed_payload_it_only_reads_with_a_reason() {
    let path = write(
        "variant-payload-read",
        &with_declaration(
            PAYLOAD_FROM_STATE,
            "reachable Ahead expect unreachable { Imp(attempts + 1) in items }",
        ),
    );
    let stdout = assert_verdicts(&path, &[("Ahead", "unreachable")]);
    assert!(
        answers(&stdout, "Ahead").contains(&(
            "rprob".into(),
            "unsupported: a computed Imp payload is supported only in a value an assignment stores"
                .into()
        )),
        "{stdout}"
    );
}

#[test]
fn a_set_of_records_without_integers_is_declined_by_sat_with_a_reason() {
    let path = write(
        "record-set-no-int",
        "model Pairs {\n\
         enum Color = Red | Blue\n\
         data Pair = { a: Color, b: Color }\n\
         var pairs: set Pair\n\
         init { no pairs }\n\
         behavior add(c: Color) { update { pairs = pairs + Pair { a: c, b: c } } }\n\
         behavior drop(p: Pair) { guard { p in pairs } update { pairs = pairs - p } }\n\
         reachable Both { #pairs = 2 }\n\
         reachable Mixed expect unreachable { Pair { a: Red, b: Blue } in pairs }\n}\n",
    );
    let stdout = assert_verdicts(&path, &[("Both", "reachable"), ("Mixed", "unreachable")]);
    assert!(
        answers(&stdout, "Both").contains(&(
            "sat".into(),
            "unsupported: records: no Alloy lowering of value semantics".into()
        )),
        "{stdout}"
    );
}

#[test]
fn a_relation_from_atoms_to_a_set_of_values_is_still_refused() {
    let path = write(
        "binary-value-set",
        "model Keys {\n\
         enum Run = R1 | R2\n\
         variant Key = Plain | Imp(Nat)\n\
         var items: Run -> set Key\n\
         init { no items }\n\
         scope Int = 0..1\n}\n",
    );
    let message = parse_error(&path);
    assert!(
        message.contains("items: a relation to Key holds one or lone value, not a set"),
        "{message}"
    );
}

#[test]
fn a_configured_set_of_records_limits_a_set_of_records() {
    let path = write(
        "record-set",
        "model Events {\n\
         data Event = { op: Nat, who: Nat }\n\
         rel allowed: set Event\n\
         fact { allowed = Event { op: 0, who: 1 } + Event { op: 1, who: 0 } }\n\
         var seen: set Event\n\
         init { no seen }\n\
         behavior see(e: Event) { guard { e in allowed and e not in seen } update { seen = seen + e } }\n\
         invariant OnlyAllowed { seen in allowed }\n\
         invariant NeverBoth expect violated { #seen < 2 }\n\
         reachable SawFirst { Event { op: 0, who: 1 } in seen }\n\
         reachable SawOther expect unreachable { Event { op: 1, who: 1 } in seen }\n\
         scope Int = 0..1\n}\n",
    );
    assert_verdicts(
        &path,
        &[
            ("OnlyAllowed", "holds"),
            ("NeverBoth", "violated"),
            ("SawFirst", "reachable"),
            ("SawOther", "unreachable"),
        ],
    );
}

#[test]
fn a_set_of_values_survives_the_ir() {
    let path = write(
        "variant-set-ir",
        "model Keys {\n\
         variant Key = ImpKey | Imp(Nat)\n\
         var items: set Key\n\
         init { no items }\n\
         behavior add(n: Nat) { update { items = items + Imp(n) } }\n\
         reachable BothHigh { Imp(1) in items and Imp(2) in items }\n\
         invariant Few { #items <= 3 }\n\
         scope Int = 0..2\n}\n",
    );
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let json = path.with_extension("json");
    std::fs::write(&json, ir).unwrap();
    let (code, stdout, stderr) = run(&[json.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(answers(&stdout, "BothHigh").contains(&("reference".into(), "reachable".into())));
    assert!(answers(&stdout, "Few").contains(&("explicit".into(), "holds".into())));
}

// 2. Record literals of an imported record.

const TYPES: &str = "export data Event = { op: Nat, who: Nat }\n";

fn imported(name: &str, root: &str, extra: &[(&str, &str)]) -> PathBuf {
    let directory = directory(name);
    std::fs::write(directory.join("types.ideal"), TYPES).unwrap();
    for (file, text) in extra {
        std::fs::write(directory.join(file), text).unwrap();
    }
    let path = directory.join("root.ideal");
    std::fs::write(&path, root).unwrap();
    path
}

const ROOT_BODY: &str = "var last: lone Event\n\
     init { no last }\n\
     behavior see() { update { last = Event { op: 1, who: 0 } } }\n\
     reachable Seen { some last and last.op = 1 }\n\
     invariant NoOther { no last or last = Event { op: 1, who: 0 } }\n\
     scope Int = 0..2\n";

#[test]
fn a_named_import_builds_record_literals() {
    let path = imported(
        "named-import",
        &format!("model C {{\n  import {{ Event }} from \"./types.ideal\"\n  {ROOT_BODY}\n}}"),
        &[],
    );
    assert_verdicts(&path, &[("Seen", "reachable"), ("NoOther", "holds")]);
}

#[test]
fn a_whole_file_import_builds_record_literals() {
    let path = imported(
        "file-import",
        &format!("model C {{\n  import \"./types.ideal\"\n  {ROOT_BODY}\n}}"),
        &[],
    );
    assert_verdicts(&path, &[("Seen", "reachable"), ("NoOther", "holds")]);
}

#[test]
fn a_component_builds_record_literals_of_an_imported_record() {
    let path = imported(
        "component-import",
        "model C {\n\
         import { Event } from \"./types.ideal\"\n\
         import { Logger } from \"./logger.ideal\"\n\
         instance log = Logger\n\
         reachable Seen { some log.last }\n\
         scope Int = 0..2\n}\n",
        &[(
            "logger.ideal",
            "import { Event } from \"./types.ideal\"\n\
             export model Logger {\n\
               var last: lone Event\n\
               init { no last }\n\
               behavior see() { update { last = Event { op: 1, who: 0 } } }\n\
               invariant OnlyOne { no last or last = Event { op: 1, who: 0 } }\n\
             }\n",
        )],
    );
    assert_verdicts(&path, &[("Seen", "reachable"), ("log_OnlyOne", "holds")]);
}

// 3. Relations pinned atom by atom.

const PINNED: &str = "model D {\n\
     enum Run = R1 | R2 | R3\n\
     rel seq: Run -> one Nat\n\
     fact { R1.seq = 1, R2.seq = 2, R3.seq = 3 }\n\
     var done: set Run\n\
     init { no done }\n\
     behavior ingest(r: Run) { guard { r not in done } update { done = done + r } }\n\
     invariant Ordered { all a, b: Run | (a in done and b in done) implies (a.seq <= b.seq or b.seq <= a.seq) }\n\
     reachable ThirdLast { R3 in done and R3.seq = 3 }\n\
     reachable SecondIsOne expect unreachable { R2.seq = 1 }\n\
     scope Int = 0..12\n}\n";

#[test]
fn every_atom_pinned_fixes_the_relation() {
    let path = write("pinned", PINNED);
    let (code, stdout, stderr) = run_within(
        &[path.to_str().unwrap(), "--checker", "all"],
        Duration::from_secs(30),
    );
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    for (question, verdict) in [
        ("Ordered", "holds"),
        ("ThirdLast", "reachable"),
        ("SecondIsOne", "unreachable"),
    ] {
        let answers = answers(&stdout, question);
        for checker in ["reference", "explicit"] {
            assert!(
                answers.contains(&(checker.to_owned(), verdict.to_owned())),
                "{question}: {answers:?}"
            );
        }
    }
}

#[test]
fn every_atom_pinned_in_init_fixes_the_state() {
    let path = write(
        "pinned-init",
        "model D {\n\
         enum Run = R1 | R2 | R3\n\
         var seq: Run -> one Nat\n\
         init { R1.seq = 1, R2.seq = 2, R3.seq = 3 }\n\
         behavior bump(r: Run) { guard { r.seq < 12 } update { seq = seq ++ r -> (r.seq + 1) } }\n\
         reachable Top { R1.seq = 12 }\n\
         reachable StartsLow expect unreachable { R3.seq < 3 }\n\
         scope Int = 0..12\n}\n",
    );
    let (code, stdout, stderr) = run_within(
        &[path.to_str().unwrap(), "--checker", "reference"],
        Duration::from_secs(30),
    );
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert!(answers(&stdout, "Top").contains(&("reference".into(), "reachable".into())));
    assert!(answers(&stdout, "StartsLow").contains(&("reference".into(), "unreachable".into())));
}

#[test]
fn some_atoms_pinned_still_choose_among_the_others() {
    let path = write(
        "partly-pinned",
        "model D {\n\
         enum Run = R1 | R2 | R3\n\
         rel seq: Run -> one Nat\n\
         fact { R1.seq = 1, R2.seq = 2 }\n\
         var done: set Run\n\
         init { no done }\n\
         behavior ingest(r: Run) { guard { r not in done } update { done = done + r } }\n\
         reachable ThirdLow { R3.seq = 0 }\n\
         reachable ThirdHigh { R3.seq = 2 }\n\
         reachable FirstMoves expect unreachable { R1.seq = 0 }\n\
         scope Int = 0..2\n}\n",
    );
    assert_verdicts(
        &path,
        &[
            ("ThirdLow", "reachable"),
            ("ThirdHigh", "reachable"),
            ("FirstMoves", "unreachable"),
        ],
    );
}

#[test]
fn conflicting_pins_leave_no_configuration() {
    let path = write(
        "conflicting-pins",
        "model D {\n\
         enum Run = R1 | R2\n\
         rel seq: Run -> one Nat\n\
         fact { R1.seq = 1, R2.seq = 2, R1.seq = 2 }\n\
         var done: set Run\n\
         init { no done }\n\
         behavior ingest(r: Run) { guard { r not in done } update { done = done + r } }\n\
         reachable Any { some done }\n\
         scope Int = 0..2\n}\n",
    );
    let (_, stdout, stderr) = run(&[path.to_str().unwrap(), "--checker", "reference"]);
    assert!(
        answers(&stdout, "Any").contains(&("reference".into(), "empty".into())),
        "{stderr}\n{stdout}"
    );
}

// 4. Enum members shared by two enums.

#[test]
fn a_shared_member_is_resolved_by_the_expected_type() {
    let path = write(
        "shared-member",
        "model E {\n\
         enum Parent = Waiting | Done\n\
         enum Child = Running | Done\n\
         var p: one Parent\n\
         var c: one Child\n\
         var finished: set Child\n\
         init { p = Waiting and c = Running and no finished }\n\
         behavior finish() { guard { c = Done } update { p = Done } }\n\
         behavior stop() { guard { c != Done } update {\n c = Done\n finished = finished + Done\n } }\n\
         invariant Ok { p = Waiting or p = Done }\n\
         invariant ChildOk { all x: Child | x = Running or x = Done }\n\
         invariant ParentAfterChild { p = Done implies c = Done }\n\
         reachable ParentDone { p = Done }\n\
         reachable ChildFinished { Done in finished }\n\
         reachable Same expect unreachable { p = Waiting and c = Done and no finished }\n}\n",
    );
    assert_verdicts(
        &path,
        &[
            ("Ok", "holds"),
            ("ChildOk", "holds"),
            ("ParentAfterChild", "holds"),
            ("ParentDone", "reachable"),
            ("ChildFinished", "reachable"),
            ("Same", "unreachable"),
        ],
    );
}

#[test]
fn a_shared_member_in_a_record_field_and_a_variant_payload() {
    let path = write(
        "shared-member-values",
        "model E {\n\
         enum Parent = Waiting | Done\n\
         enum Child = Running | Done\n\
         data Step = { child: Child, n: Nat }\n\
         variant Note = Quiet | Said(Parent)\n\
         var last: lone Step\n\
         var note: one Note\n\
         init { no last and note = Quiet() }\n\
         behavior go() { update {\n last = Step { child: Done, n: 0 }\n note = Said(Done)\n } }\n\
         reachable Went { some last and last.child = Done and note = Said(Done) }\n\
         scope Int = 0..1\n}\n",
    );
    assert_verdicts(&path, &[("Went", "reachable")]);
}

#[test]
fn an_ambiguous_shared_member_names_both_enums() {
    let path = write(
        "ambiguous-member",
        "model E {\n\
         enum Parent = Waiting | Done\n\
         enum Child = Running | Done\n\
         var p: one Parent\n\
         init { p = Waiting }\n\
         reachable Bad { some Done }\n}\n",
    );
    let message = parse_error(&path);
    assert!(message.contains("Done"), "{message}");
    assert!(message.contains("Parent"), "{message}");
    assert!(message.contains("Child"), "{message}");
    assert!(message.contains("expected"), "{message}");
}

#[test]
fn a_member_shared_with_another_kind_of_name_is_still_a_duplicate() {
    let path = write(
        "member-and-sig",
        "model E {\n\
         entity Done\n\
         enum Parent = Waiting | Done\n\
         var p: one Parent\n\
         init { p = Waiting }\n\
         scope Done = 1\n}\n",
    );
    let message = parse_error(&path);
    assert!(message.contains("duplicate name Done"), "{message}");
}

const SHARED: &str = "model E {\n\
     enum Parent = Waiting | Done\n\
     enum Child = Running | Done\n\
     var p: one Parent\n\
     init { p = Waiting }\n\
     behavior finish() { update { p = Done } }\n\
     invariant Ok { p = Waiting or p = Done }\n\
     reachable Finished { p = Done }\n}\n";

#[test]
fn every_checker_answers_a_model_with_a_shared_member() {
    let path = write("shared-all", SHARED);
    let stdout = assert_verdicts(&path, &[("Ok", "holds"), ("Finished", "reachable")]);
    let answers = answers(&stdout, "Finished");
    for checker in ["rprob", "sat"] {
        assert!(
            answers.contains(&(checker.into(), "reachable".into())),
            "{answers:?}"
        );
    }
}

#[test]
fn a_shared_member_survives_the_ir() {
    let path = write("shared-ir", SHARED);
    let (code, ir, stderr) = run(&["generate", path.to_str().unwrap(), "ir"]);
    assert_eq!(code, Some(0), "{stderr}");
    let json = path.with_extension("json");
    std::fs::write(&json, ir).unwrap();
    let (code, stdout, stderr) = run(&[json.to_str().unwrap(), "--checker", "all"]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(answers(&stdout, "Finished").contains(&("explicit".into(), "reachable".into())));
    assert!(answers(&stdout, "Ok").contains(&("reference".into(), "holds".into())));
}

#[test]
fn the_internal_name_of_a_shared_member_is_not_source_syntax() {
    let path = write(
        "shared-internal",
        &SHARED.replace("p = Waiting or p = Done", "p = Waiting or p = Parent_Done"),
    );
    let message = parse_error(&path);
    assert!(message.contains("unknown name Parent_Done"), "{message}");
}

#[test]
fn a_quantified_variable_cannot_hide_a_shared_member() {
    let path = write(
        "shared-shadow",
        &with_declaration(SHARED, "invariant Hidden { all Done: Parent | some Done }"),
    );
    let message = parse_error(&path);
    assert!(message.contains("Done shadows another name"), "{message}");
}

// Review of #236.

#[test]
fn both_branches_of_a_conditional_take_the_expected_enum() {
    let path = write(
        "shared-conditional",
        "model T {\n\
         enum Parent = Waiting | Done\n\
         enum Child = Waiting | Done\n\
         var p: one Parent\n\
         init { p = Waiting }\n\
         behavior flip() { update { p = if { p = Waiting } then Done else Waiting } }\n\
         reachable Flipped { p = Done }\n}\n",
    );
    assert_verdicts(&path, &[("Flipped", "reachable")]);
}

#[test]
fn the_keys_of_without_keys_take_the_source_enum() {
    let path = write(
        "shared-without-keys",
        "model K {\n\
         enum Parent = Waiting | Done\n\
         enum Child = Waiting | Done\n\
         var r: Parent -> set Child\n\
         init { r = Parent -> Child }\n\
         behavior drop() { update { r = withoutKeys(r, Done) } }\n\
         reachable Dropped { no Done.r and some r }\n}\n",
    );
    let stdout = assert_verdicts(&path, &[]);
    assert!(stdout.contains("Dropped"), "{stdout}");
}

#[test]
fn an_observation_predicate_resolves_shared_members_like_the_source() {
    let path = write(
        "shared-observation",
        "model W {\n\
         enum Parent = Waiting | Done\n\
         enum Child = Running | Done\n\
         var p: one Parent\n\
         init { p = Waiting }\n\
         behavior finish() { update { p = Done } }\n\
         invariant Ok { p = Waiting or p = Done }\n}\n",
    );
    let model = path.to_str().unwrap();
    let (code, stdout, stderr) = run(&["witness-step", model, "finish", "after(p) = Done"]);
    assert_eq!(code, Some(0), "{stderr}\n{stdout}");
    assert!(stdout.contains("\"complete\": true"), "{stdout}");
    let (code, stdout, stderr) = run(&["witness-step", model, "finish", "after(p) = Parent_Done"]);
    assert_ne!(code, Some(0), "{stdout}");
    assert!(stderr.contains("unknown name Parent_Done"), "{stderr}");
}

#[test]
fn unclosed_record_declarations_are_rejected_in_linear_time() {
    let mut source = String::from("model M {\n");
    for _ in 0..90_000 {
        source.push_str("data R = { ");
    }
    let path = write("unclosed-records", &source);
    let (code, stdout, stderr) = run_within(&[path.to_str().unwrap()], Duration::from_secs(3));
    assert_eq!(code, Some(2), "{stdout}{stderr}");
}

// #240: a shared member inside a pair takes its enum from the relation.

#[test]
fn a_shared_member_on_the_right_of_override_takes_the_relation_target() {
    let path = write(
        "shared-override-pair",
        "model SharedMemberArrow {\n\
         enum Handler = H1 | H2\n\
         enum Action = Read | Decide\n\
         enum Phase = Start | Decide | Done\n\
         var pc: Handler -> one Phase\n\
         init { pc = Handler -> Start }\n\
         behavior read(h: Handler) {\n\
           guard { h.pc = Start }\n\
           update { pc = pc ++ h -> Decide }\n\
         }\n\
         reachable Deciding { some h: Handler | h.pc = Decide }\n\
         invariant NeverDone { all h: Handler | h.pc != Done }\n}\n",
    );
    assert_verdicts(&path, &[("Deciding", "reachable"), ("NeverDone", "holds")]);
}

#[test]
fn a_shared_member_in_a_pair_added_to_compared_with_or_removed_from_a_relation() {
    let path = write(
        "shared-union-pair",
        "model SharedMemberPairs {\n\
         enum Handler = H1 | H2\n\
         enum Action = Read | Decide\n\
         enum Phase = Start | Decide | Done\n\
         var seen: Handler -> set Phase\n\
         init { no seen }\n\
         behavior see(h: Handler) { update { seen = seen + (h -> Decide) } }\n\
         behavior forget(h: Handler) {\n\
           guard { (h -> Decide) in seen }\n\
           update { seen = seen - (h -> Decide) }\n\
         }\n\
         reachable Seen { some h: Handler | Decide in h.seen }\n\
         reachable SeenFirst { H1 -> Decide in seen }\n\
         invariant OnlyDecide { all h: Handler | h.seen in Decide }\n}\n",
    );
    assert_verdicts(
        &path,
        &[
            ("Seen", "reachable"),
            ("SeenFirst", "reachable"),
            ("OnlyDecide", "holds"),
        ],
    );
}

// #241: steps and action are keywords only where the grammar needs them.

#[test]
fn steps_names_a_top_level_variable() {
    let path = write(
        "steps-variable",
        "model StepsName {\n\
         var steps: one Nat\n\
         init { steps = 0 }\n\
         behavior tick() { guard { steps < 2 } update { steps = steps + 1 } }\n\
         invariant Bounded { steps <= 2 }\n\
         invariant NeverTwo expect violated { steps < 2 }\n\
         reachable Two { steps = 2 }\n\
         scope Int = 0..2, steps = 3\n}\n",
    );
    assert_verdicts(
        &path,
        &[
            ("Bounded", "holds"),
            ("NeverTwo", "violated"),
            ("Two", "reachable"),
        ],
    );
}

#[test]
fn every_checker_answers_variables_named_steps_and_action() {
    let path = write(
        "steps-action-all",
        "model M {\n\
         enum S = A | B\n\
         var steps: one S\n\
         var action: one S\n\
         init { steps = A and action = A }\n\
         behavior go() { update { steps = B } }\n\
         reachable Bs { steps = B }\n\
         invariant Act { action = A }\n\
         scope steps = 3\n}\n",
    );
    let stdout = assert_verdicts(&path, &[("Bs", "reachable"), ("Act", "holds")]);
    let answers = answers(&stdout, "Bs");
    for checker in ["rprob", "sat"] {
        assert!(
            answers.contains(&(checker.into(), "reachable".into())),
            "{answers:?}"
        );
    }
}

#[test]
fn action_names_a_record_field() {
    let path = write(
        "action-field",
        "model ReservedFieldAction {\n\
         enum Kind = Read | Decide\n\
         data Event = { action: Kind }\n\
         var e: lone Event\n\
         init { no e }\n\
         behavior record_it(k: Kind) { update { e = Event { action: k } } }\n\
         reachable Decided { some e and e.action = Decide }\n\
         invariant Kinds { no e or e.action = Read or e.action = Decide }\n}\n",
    );
    assert_verdicts(&path, &[("Decided", "reachable"), ("Kinds", "holds")]);
}

#[test]
fn a_sort_named_steps_is_refused_because_scope_steps_means_the_step_bound() {
    let path = write(
        "steps-sig",
        "model M {\n\
         entity steps\n\
         var s: set steps\n\
         init { no s }\n}\n",
    );
    let message = parse_error(&path);
    assert!(message.contains("steps"), "{message}");
    assert!(message.contains("scope"), "{message}");
}
