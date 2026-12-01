---
name: security-audit
description: Security guidance and vulnerability review for codebases, APIs, services, CLI tools, libraries, and daemons. Use for security questions, focused reviews, vulnerability research, security audits, or pen tests. Run the complete workflow only for explicit codebase audit or pen-test requests, full/comprehensive/end-to-end reviews, or requested report artifacts.
---

# Security Audit

Find vulnerabilities that violate a real trust boundary. Give owners source evidence,
reproduction, priority and the smallest effective fix. A candidate without a concrete
affected principal, resource or security outcome is not a confirmed finding.

## Operating modes

Use focused guidance for specific questions and source reviews. Use the six-phase
workflow for an explicit full audit or requested report. Do not create a full report
merely because this skill was loaded. Follow the task's existing scope and authority.

## Reviewers and execution

A single reviewer can perform every phase sequentially. Tool use depends on the
available environment; parallel sub-agents are optional, never a prerequisite.
Delegate only when available and authorized. The role names parent, hunter, critic
and verifier describe responsibilities, not a required number of people or models.

Use a separate disconfirmation pass for candidate validation and a final consistency
pass. An independent reviewer can strengthen either pass, but lack of one does not
block execution or confirmation supported by complete evidence. Record the actual
review mode and do not describe a single-reviewer pass as independent verification.

Root, unsandboxed execution, network access, real OS interfaces, writable source and
toolchains, and dependency installation may be necessary for system-code validation.
They are permitted when authorized by the task and allowed by the environment.
The operator is responsible for securing the host, choosing privileges, isolation,
credentials, network access, working directories, resource limits and retention.
There is no universal sandbox, network-off, empty-environment, read-only mount,
scratch-only write or low-resource prerequisite. Do not bypass enforced platform
restrictions. Preserve repository-specific offline and dependency policies.

Record the actual execution conditions needed to reproduce the result. Keep secrets
out of commands, logs and retained artifacts. Use fixtures and dummy data where they
answer the question; use authorized real-system observations when they are necessary.
Do not assume permission to affect unrelated systems, identities or data, publish,
modify releases or spend paid resources. Work that is genuinely unavailable remains
needs_validation with the exact missing fact; an absent sandbox or sub-agent alone
is not a validation blocker.

Read source before executing unfamiliar scripts. Make source changes and run builds,
tests, browsers, emulators or fuzzers within the task's authorization. Preserve
unrelated edits and distinguish pre-fix evidence from changed-source validation.

## Full audit setup and records

Resolve the skill directory, target repository, source ref and dirty state, scope,
selected companions and output directory. Use task/repository conventions for the
output directory and avoid overwriting unrelated results. For structured report output, the coordinator maintains:

- run-metadata.json
- architecture.md
- coverage-ledger.json
- findings.json
- REPORT.md
- FINDINGS-DETAIL.md
- NEEDS-VALIDATION.md

Record run_id, repo, target, source_ref, profile, scope_paths, budget (null if unset),
execution_policy (the actual operator-managed setup), selected companions, prior-run
paths, reviewer/pass ownership, review_mode and run_status. Record actual root,
network and isolation choices, rather than asserting a sandbox was used.

The ledger's agent_id can identify a sequential review pass. Record its actual actor
in run metadata. Distinct pass IDs preserve reassignment history without implying
multiple agents or independent review. Keep the validators' canonical ID syntax.

## Artifact retention

Build and test outputs may use the authorized workspace and system paths. The
operator chooses isolation and file-handling protections suitable for those inputs;
a directory-descriptor promotion pipeline is not mandatory. Verify retained files
are the intended non-secret outputs, retain their source/configuration identity, and
avoid blindly following untrusted links or special files while collecting evidence.

For ledger compatibility, collect selected evidence under
agents/<check.agent_id>/artifacts/. This is an evidence layout, not an execution
sandbox. A single reviewer may write shared records and its pass artifacts directly.
Record exact commands, inputs, relevant non-secret environment settings and results.
Do not dump credentials or the complete ambient environment.

## Coverage, profiles and budget

Build a deterministic coverage plan before hunting. Review current source for prior
findings and coverage units; a prior commit or passing run alone does not establish
that relevant code and conditions remain unchanged. Carry unchanged evidence with
its provenance, revalidate changed paths, and retain unresolved or deferred work.
Never suppress coverage merely because a prior run marked a unit covered.

Use quick, standard or deep according to scope and available time. Quick is a bounded
pass with one coverage review; standard uses the workflow below; deep adds lifecycle,
subsystem and disconfirmation passes. Scoped runs state their excluded paths.
Profiles change breadth, not the evidence required for a finding.

Honor a user-set time, resource or delegation budget. Do not impose a minimum agent
count, mandatory invocation reserves or extra approval solely because one reviewer
is doing the work. Reserve effort for candidate validation and reporting. If the
agreed budget leaves actual coverage or validation unfinished, preserve that work
in the ledger and report the exact incomplete reason. Do not exceed the budget or
claim complete coverage for deferred units.

## Core principles

### Require a boundary and result

For every candidate, name the lower-trust principal, accepted input or action, intended control, crossed boundary, affected principal or resource, and concrete observed or owner-observable result. Do not elevate a missing best practice, guessed deployment behavior, generic parser crash, or self-impact into a security finding.

### Use bounded local evidence

Static analysis establishes the source path. Operator-authorized checks resolve behavior in the actual execution environment: a minimal function harness, existing unit test, small parser fixture, dummy-tenant integration test, locally rendered configuration, or bounded isolated-loopback client. Stop at a wrong return value, unauthorized dummy record, sanitizer finding, policy difference, or other minimum effect. Keep validation within the authorized task and avoid unnecessary impact expansion.

### Respect source visibility

Deployment controls, proxy behavior, provider settings, browser headers, identity policy, broker ACLs, packaging, and topology are real controls. If they are required and absent from the repository, do not assume either presence or absence. Use `needs_validation` with the exact missing fact and an operator-authorized observation or validation plan.

### Separate priority from certainty

Only `confirmed` records receive severity. Likelihood and impact must reflect the demonstrated conditions and result; overall severity cannot exceed demonstrated impact. `needs_validation` means a specific source-grounded boundary hypothesis is blocked, not a low-confidence confirmed vulnerability, and it has no severity.

Calibrate overall severity with these anchors:

- **critical** — an unauthenticated actor gains code execution, full data-store access, or takeover of arbitrary accounts.
- **high** — an actor fully defeats an explicit security control with real consequences: authentication bypass, cross-tenant read or write, stored script execution affecting other users, authenticated code execution, or an unauthenticated remote stop of a shared service.
- **medium** — a real boundary violation with limited blast radius, uncommon preconditions, or consequences confined to a narrow resource set.
- **low** — disclosure of non-secret internals, or an effect requiring sustained effort for minimal gain.
- **informational** — a confirmed but minimal-impact observation, useful mainly as a prerequisite inside a larger finding.

The high/medium discriminator: does the demonstrated result fully defeat an explicit control for an action with real consequences, or only weaken it? If you cannot state the concrete damage, the severity is lower than it feels.

### Recommend the smallest effective source fix

For each confirmed finding, identify the invariant the code must enforce and the narrowest source change that enforces it at the last trusted decision point. Prefer specific repository-relative changes and regression tests over generic hardening advice. Implement fixes when the task authorizes changes; preserve unrelated work, retain the original evidence, and validate the changed source.

## Full audit workflow

1. **Reconnaissance** — map architecture, trust boundaries, inputs, execution paths,
   prior evidence and deterministic coverage with RECONNAISSANCE.md. Perform the
   reconnaissance passes yourself or delegate them when authorized.
2. **Coverage-led hunting** — review assigned ledger units using HUNTING.md,
   ATTACK-CLASSES.md and relevant domain companions. Review coverage gaps after
   each wave; a separate agent is optional.
3. **Candidate validation** — consolidate fingerprints, try to disprove every
   candidate and reproduce decisive observations under the operator-managed
   execution policy. Follow VALIDATION-AND-REPORTING.md.
4. **Structured output** — write confirmed, needs_validation and rejected records;
   run validate-findings.cjs and validate-coverage-ledger.cjs when producing those
   formats. Node.js is required only for these bundled validators.
5. **Final record review** — recheck current-source claims and reconcile prose,
   records and evidence. Use independent review if available and authorized;
   otherwise record a single-reviewer consistency/disconfirmation pass.
6. **Report** — use the requested channel and format. For structured reports, derive
   REPORT.md, FINDINGS-DETAIL.md and NEEDS-VALIDATION.md from validated records.
   State scope, execution conditions, review mode and limits.

Finish with complete records and passing applicable validators, or an explicitly
incomplete report identifying the actual coverage/validation gap. A report must
never describe missing evidence as a confirmed vulnerability.

## Anti-patterns

- Treating a checklist deviation or missing sandbox as a confirmed vulnerability.
- Inferring reachability, provider configuration or hardware enforcement from labels.
- Claiming a runtime effect or impact stronger than the observed result.
- Reusing stale evidence after source or conditions change.
- Hiding unresolved candidates, incomplete coverage or actual execution conditions.
- Claiming independent review when all passes used the same reviewer.
- Recording secrets or exceeding the operator-authorized task scope.
