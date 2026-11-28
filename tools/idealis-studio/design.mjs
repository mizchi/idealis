const list = (value) => (Array.isArray(value) ? value : []);

export function vocabulary(specTerms, dictionary, model) {
  if (!dictionary) return specTerms;
  const terms = new Map(specTerms.map((term) => [term.id, term]));
  for (const term of dictionary.terms) {
    const original = terms.get(term.id);
    const external = list(original?.model).filter(
      (reference) => reference.path !== model,
    );
    terms.set(term.id, {
      ...original,
      ...term,
      model: [
        ...external,
        ...term.targets.map((name) => ({ name, path: model })),
      ],
    });
  }
  return [...terms.values()];
}

function resolveCode(ref, files) {
  const resolved =
    typeof ref?.symbol === "string" &&
    ref.symbol.length > 0 &&
    typeof files[ref.path] === "string" &&
    files[ref.path].split(/[^\p{L}\p{N}_$]+/u).includes(ref.symbol);
  return { ...ref, resolved };
}

export function designOverview({
  domains,
  owners,
  specification,
  stateCatalog,
  actions,
  files,
  model,
}) {
  const termIds = new Set(specification.terms.map(({ id }) => id));
  const contexts = domains.flatMap((domain) => domain.contexts ?? [domain]);
  const knownContexts = new Set(contexts.map(({ id }) => id));
  const groundings = specification.groundings
    .filter((ref) => ref.model === model)
    .map((ref) => ({
      ...ref,
      implementation: resolveCode(ref.implementation, files),
      test: resolveCode(ref.test, files),
    }));
  const issues = [];
  for (const { id, context, terms, claims } of specification.rules) {
    if (context && !knownContexts.has(context))
      issues.push(`${id}: 不明な境界コンテキスト ${context}`);
    for (const claim of claims) {
      if (claim.model === model && !claim.resolved)
        issues.push(`${id}: 未解決の検査 ${claim.check}`);
    }
    for (const term of list(terms)) {
      if (!termIds.has(term)) issues.push(`${id}: 不明な用語 ID ${term}`);
    }
  }
  for (const { context, implementation, test } of groundings) {
    if (context && !knownContexts.has(context))
      issues.push(`実装接続: 不明な境界コンテキスト ${context}`);
    for (const ref of [implementation, test]) {
      if (!ref.resolved)
        issues.push(
          `参照を解決できません: ${ref.path ?? "ファイル未指定"} · ${ref.symbol ?? "シンボル未指定"}`,
        );
    }
  }
  const byState = new Map(stateCatalog.map((state) => [state.name, state]));
  const projectRules = specification.rules.filter(
    ({ context }) => !knownContexts.has(context),
  );
  return {
    issues,
    rules: projectRules.map(({ id }) => id),
    groundings: groundings.filter(({ context }) => !knownContexts.has(context)),
    domains: domains.map((domain) => ({
      id: domain.id,
      name: domain.name,
      contexts: (domain.contexts ?? [domain]).map((context) => {
        const members = new Set(context.models);
        const rules = specification.rules.filter(
          (rule) => rule.context === context.id,
        );
        const terms = new Set(rules.flatMap((rule) => list(rule.terms)));
        for (const term of specification.terms) {
          const local = list(term.model).some(({ path, name }) => {
            if (path !== model) return false;
            return (
              members.has(owners[name]) ||
              byState
                .get(name)
                ?.ports.some(({ model: instance }) => members.has(instance))
            );
          });
          if (local || term.context === context.id) terms.add(term.id);
        }
        return {
          ...context,
          actions: actions
            .filter(({ name }) => members.has(owners[name]))
            .map(({ name }) => name),
          states: stateCatalog
            .filter(
              (state) =>
                members.has(state.owner) ||
                state.ports.some(({ model }) => members.has(model)),
            )
            .map(({ name }) => name),
          terms: [...terms].filter((id) => termIds.has(id)),
          rules: rules.map(({ id }) => id),
          checks: [
            ...new Set(
              rules.flatMap(({ claims }) =>
                claims
                  .filter(({ resolved }) => resolved)
                  .map(({ check }) => check),
              ),
            ),
          ],
          groundings: groundings.filter((ref) => ref.context === context.id),
        };
      }),
    })),
  };
}
