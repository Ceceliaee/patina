# Evidence for a simplification

## Who still depends on it?

Search symbols and serialized names. Trace callers, configuration, manifests, registrations, generated code and package entry points. Empty search results only identify a candidate.

- If a runtime caller exists, show how it reaches the surviving implementation.
- For dynamic dispatch, follow the wire variant to the handler and its permission checks. Check callbacks, registries, loaders and alternate entry points.
- For test-only or documented uses, identify the protected promise. Preserve independent regression coverage. An assertion that only pins a removed implementation detail may retire with that detail.
- For released formats or integrations, verify the [compatibility boundary](../../../../docs/architecture.md#共享与兼容边界) and exit condition. Trace SQLite upgrades, repair, [backup readers](../../../../docs/release.md#旧备份读取器的丢弃窗口), rollback and updater paths outside the window process.

Withhold the deletion recommendation while a supported or dynamic use remains unresolved. Where multiple strategies remain intentional, preserve the distinction.

## What does the apparent duplication protect?

**Trust.** Trace a copy, validator or fallback back to its input. Separate typed internal values from IPC, files, persisted data and network input. A hostile test object alone cannot establish a real boundary. Preserve validation, caller identity, path protection, capability denials and credential handling at the actual entry.

**Lifecycle.** Map creation, mutation, observation, publication, persistence, cancellation and cleanup. Check timers, listeners, in-flight requests and late callbacks. Collapse flags that mirror the same fact only if ordering, deduplication, cleanup after cancellation and recovery still have an owner. For example, a cache clear may invalidate publication while a separate pending marker prevents duplicate work.

**Placement.** Check the [placement map](../../../../docs/architecture.md#代码落点). Keep feature logic with its owner. Renaming a registry, putting its state in a generic controller or shifting it to a shared control may retain all its cost.

## What is the net effect?

For a proposed dependency, estimate surviving adapters, configuration, error translation, tests and transitive cost first. Stop if the same complexity remains. Before recommending adoption, check exact API coverage, behavior differences, license, maintenance and fit with the affected Windows, GPUI or runtime environment.

Compare proposed and actual removals. Check the old mechanism, caller migration, configuration, dedicated tests and guidance. Where reporting counts, separate additions and deletions by category. Retain meaningful tests even when they grow. Cosmetic compression, deleted prose or an incidental bug fix cannot demonstrate that a production mechanism disappeared.
