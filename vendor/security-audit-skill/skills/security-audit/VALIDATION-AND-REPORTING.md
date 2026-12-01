# Validation, Structured Output, Final Review, and Reporting

## Phase 3: Validate every candidate

Consolidate candidates by fingerprint and root cause. Re-read the cited current
source and try to disprove each proposed confirmed or needs_validation record in a
dedicated pass. Another reviewer is optional. A single reviewer may perform all
passes sequentially; record that mode without claiming independent verification.

Run necessary checks under SKILL.md's operator-managed execution policy. Root,
networking, writable source/toolchains, dependency installation and unsandboxed
execution are permitted within task authorization and actual platform restrictions.
The operator secures the environment. A missing sandbox or sub-agent is not a blocker.

For each candidate:

1. Verify the lower-trust entry, exact input, ordered trace, preventing controls,
   conditions, affected resource and claimed result against current source.
2. Reproduce the decisive result when needed. Record exact commands, relevant
   non-secret environment/configuration, privileges, inputs and observed output.
   Use local fixtures or authorized system observations according to the task.
3. Try the strongest plausible counterexample or alternative explanation. Distinguish
   a safe rejection, caller-contract violation or intended authority from a real
   boundary violation. Do not infer stronger impact from a crash or label alone.
4. Confirm only when the complete trace and observed effect support the claim.
   Keep needs_validation for a decisive unobserved fact; reject a disproved claim.
5. Preserve the fingerprint for the same root cause across state changes and prior
   runs. Revalidate changed source instead of inheriting a historical verdict.

## Retaining evidence

The operator chooses execution paths, isolation, credentials and resource limits.
Reviewers may retain intended non-secret artifacts and update shared records
directly. Check artifact identity and regular-file contents; avoid blindly following
untrusted links or special files. A directory-descriptor promotion pipeline is not
mandatory. Keep exact source/configuration identity and provenance.

For the bundled ledger format, use canonical lowercase review-pass IDs in agent_id
and selected evidence under agents/<check.agent_id>/artifacts/. The run metadata
identifies the actual actor behind each pass. Different pass IDs do not imply
independent people or models. Preserve archived attempts and do not substitute
stale artifacts for a new check. Source-only checks use method: source and artifact:
null; execution checks use method: local and the retained artifact path. Keep the
unit's reviewed_paths equal to the union across its checks.

## Phase 4: Structured records

When structured output is requested, read report-schema.json and produce one record
per fingerprint, sorted deterministically. The schema rejects unknown fields:

- confirmed: complete source trace, observed execution evidence, conditions,
  remediation, severity and confidence. Separate likelihood, demonstrated impact
  and overall severity; overall severity cannot exceed demonstrated impact.
- needs_validation: a source-grounded claimed root cause, exact unresolved blockers
  and an applicable validation plan. It receives no severity.
- rejected: a disproved source-grounded candidate and its refuting evidence.

Do not relabel an unvalidated idea as a finding. Fix format errors against original
evidence without inventing missing facts. Use validate-findings.cjs and
validate-coverage-ledger.cjs for these formats. Node.js is needed for those scripts;
validator success establishes format and ledger consistency, not security.

The validators' input, path and artifact checks remain applicable to their file
formats. They do not require a sandbox, root denial, another reviewer or a network-off
host. Use the task's selected report format when structured artifacts are not needed.

## Phase 5: Final record review

Recheck every retained confirmed and needs_validation record for source accuracy,
input shape, conditions, observed result, root cause, affected resource, impact,
remediation and severity. A separate reviewer is useful when available and
authorized; otherwise perform a sequential consistency/disconfirmation pass and
state that limitation. Do not stop solely because an independent model is absent.

Recheck material replacements before accepting them, especially a stronger verdict
or changed trace, input, observation, impact or severity. Keep a genuine unresolved
claim pending until its evidence supports a final disposition. Validate affected
structured records and coverage again after a replacement. Never claim independent
review for work performed by the same reviewer.

## Phase 6: Report

Use the task's requested channel and repository documentation conventions. For a
structured full report, derive REPORT.md, FINDINGS-DETAIL.md and NEEDS-VALIDATION.md
from the final records. Include source ref, dirty state, scope, covered and deferred
work, execution conditions, review mode, observed findings and precise limits.

Report completed coverage only when all in-scope units and candidate dispositions
are supported. If an agreed budget, unavailable runtime, hardware or other decisive
fact prevents completion, record the actual reason and disclose the gap. An absent
sandbox, optional promotion procedure or parallel reviewer alone is not such a gap.

Describe root cause, source location, reproduction and the smallest effective fix
without exposing credentials or unrelated private data. Keep prose and structured
records consistent. Do not claim blanket safety from tests or a single audit pass.
