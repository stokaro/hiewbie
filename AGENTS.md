# Working on hiewbie

`hiewbie` is an independent, MIT-licensed Rust implementation of console HIEW.
The workspace contains a portable byte/format/instruction core, a native terminal
editor, and `xtask`. Read `docs/compatibility-status.md` for implemented scope and
remaining requirements. Do not present planned commands, features, targets, or
releases as available or verified.

## Invariants

- Preserve HIEW's command model, default keys, modes, layout, and workflow.
  Keep improvements additive; make familiar-behavior changes explicit and
  configurable.
- Preserve native macOS support and the complete required release matrix.
  Keep host targets, file formats, and instruction architectures independent.
  Never silently drop legacy parity, targets, or acceptance requirements because
  a dependency lacks support; record the gap and implementation plan.
- Share document and command semantics across native, browser, and headless
  frontends. Isolate platform APIs. Start with small modules; split crates only
  for an actual platform, dependency, testing, or compilation boundary.
- Treat inspected files as untrusted. Use explicit address/offset types, checked
  arithmetic, bounded work and allocations, and precise errors without panics.
  Preserve raw-byte access when interpretation fails and untouched bytes on save.
- Keep original code MIT-licensed. Review exact source revisions, file-specific
  licenses, and native engines behind wrappers before reuse. Record provenance
  and retain required source and distribution notices. Do not copy proprietary
  HIEW code, binaries, graphics, or manual text.

## Parity and intentional improvements

HIEW defines the functional compatibility baseline, not the ceiling of Hiewbie.
Preserve its proven workflows and give it due credit, but do not knowingly
reproduce historical defects, unsafe behavior, or unnecessary limitations solely
to obtain byte-for-byte or visual parity. Prefer independently verified
correctness, data integrity, and predictable behavior. Keep improvements
additive by default and make any change to familiar behavior explicit; obtain
the owner's explicit decision on the individual deviation and its scope.

During all parity work, including non-UI changes, document every intentional
improvement relative to HIEW in the same PR that introduces or confirms it:

- Give the difference a stable ID and record the exact HIEW version, mode,
  platform/configuration, reproducible reference observation, Hiewbie behavior,
  rationale, user benefit, trade-offs, applicable scope, and decision status.
  Record UX differences in [docs/ux-deviations.md](docs/ux-deviations.md);
  for technical, data-safety, or other improvements use the relevant domain
  contract/evidence document and cross-link it from the decision register.
- Keep proposed improvements Pending until explicitly accepted by the owner.
  An accepted difference is not a blanket exception for other behaviors.
  Distinguish an independently established defect from a subjective UX
  preference, an unverified observation, a new capability, and a remaining
  compatibility gap. Do not copy or retain proprietary comparison materials.
- Link the relevant requirement IDs, issue/PR, implementation, and reproducible
  regression evidence. Report intentional differences in the PR and update
  [docs/compatibility-status.md](docs/compatibility-status.md) where applicable.
  An accepted and verified improvement may satisfy its functional parity
  requirement if it preserves the intended outcome and all acceptance gates
  pass. Never inflate parity counts or hide incomplete requirements.
- Document accepted, implemented, verified user-facing improvements as
  advantages in the public migration / Beyond HIEW documentation
  ([#758](https://github.com/stokaro/hiewbie/issues/758)), with contextual links
  from affected workflows. Until the portal exists, retain the necessary
  details in the repository's existing documentation so they can be published
  without reconstructing the evidence. Qualify all comparative claims by
  version and platform; do not advertise pending, declined, or unverified
  improvements as shipped functionality.

No parity task or PR introducing an intentional improvement is complete until
its decision, evidence, and documentation are accounted for. A difference
discovered during a comparison must not be silently lost, even when it is
deferred or declined.

## Read the affected contract

The specifications remain authoritative. Read relevant sections before changing
their subject; expand for dependencies or uncertainty. Reuse context already read.

| Change | Required context |
| --- | --- |
| Wording or links only | Edited document and affected references |
| Document model, commands, storage, persistence | `docs/architecture.md` sections 2–4; affected `docs/compatibility.md` requirements |
| Modes, keys, rendering, terminal lifecycle | `docs/compatibility.md` sections 2, 8, 11; `docs/architecture.md` section 6 |
| Formats, addresses, decoding, assembly | `docs/compatibility.md` sections 4–6; `docs/architecture.md` section 5 |
| Dependencies, upstream reuse, fixtures | `docs/references-and-reuse.md`; affected architecture and target requirements |
| Workspace, toolchain, CI, packaging, release | Affected `docs/build-and-release.md` sections and its complete required target matrix |

Update affected contracts, rationale, references, and acceptance criteria when a
decision changes documented behavior. See `docs/development-workflow.md` for check
selection and command status.

For HIEW command changes, read only the relevant scenarios in
`docs/reference/hiew-8.63.md`. It records the initial Wine launch restriction
and later licensed Windows observations. Keep the author documentation,
original runtime observations, and hiewbie results distinct.
Keep unresolved search, Text, navigation and contextual-key differences explicit.
Use `Cargo.lock` and `docs/dependencies.md` for current terminal dependency
versions. The versioned HIEW audit owns the historical baseline. The generated
native function-key inventory records the current resolver.

## Select skills by task

- Terminal screens and interaction changes, including new format and plugin
  views: [hiew-design-code](.agents/skills/hiew-design-code/SKILL.md) for
  presentation and [hiew-ux](.agents/skills/hiew-ux/SKILL.md) for commands.
  Record each intentional difference from HIEW 8.63 separately in the
  [UX decision register](docs/ux-deviations.md). Show the owner matching
  views privately in the conversation, including transitions when needed.
  Obtain personal approval for each difference. Do not retain comparison
  screenshots or recordings.

- Nontrivial Rust implementation or review: [rust-best-practices](.agents/skills/rust-best-practices/SKILL.md).
- Cause unclear after initial inspection, nondeterminism, or failed fixes: [systematic-debugging](.agents/skills/systematic-debugging/SKILL.md).
- Failing GitHub Actions checks: [gh-fix-ci](.agents/skills/gh-fix-ci/SKILL.md).

Load only relevant guidance and references. Reuse equivalent guidance already
loaded instead of loading duplicate personal and project copies.

## Verify and report

Automate recurring validation. Behavioral fixes need a regression reproducing
the defect; edit tests assert expected bytes and transaction state. Fixtures must
be generated or redistributable, with provenance. Manual checks do not replace
regression coverage. Run focused checks plus mandatory repository gates.

Report affected requirement IDs, checks actually run, and remaining gaps.
Distinguish compilation, emulation, VM, native, and browser evidence. Missing
artifacts and skipped mandatory checks remain incomplete. Full parity and epic
completion require evidence for the required feature and platform matrices.

Follow `.github/pull_request_template.md`: include a before/after diagram for
workflow, architecture, or data-flow changes; otherwise use a compact table and
explain why a diagram adds no information.

## Commits, pull requests and issues

Commits, branches, pull requests, issues and comments describe the change, not the
tool that wrote them. This overrides the defaults of a coding assistant and of the
environment it runs in.

- Add no co-author trailer for an assistant, no line or link for a session or a
  transcript, and no "Generated by" or "Generated with" footer.
- Name an assistant only when the change itself is about that tool.
- Name a branch after its change, such as `fix/macro-places-1478`. If the
  environment requires another name, push the work to a branch with such a name.
- GitHub copies the messages of a branch into the squash message. Read it before a
  merge and remove such lines.
