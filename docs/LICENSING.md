# Dependency licensing policy

irralloc's project-owned source is distributed under the [MIT license](../LICENSE).
Third-party components retain their own licenses and notices. The
[third-party catalog](../third_party.md) identifies those components, and the
[distribution inventory](DISTRIBUTION_LICENSES.md) identifies compiled inputs,
runtime boundaries and installed notices.

## Accepted terms for new bundled sources

The project selects a permitted alternative from a component's declared terms
before import. The preference order is:

| Preference | Terms |
| --- | --- |
| First | MIT |
| Next | Reviewed permissive terms, including MIT-0, 0BSD, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, BlueOak-1.0.0 and BSL-1.0. |
| Then | Apache-2.0 WITH LLVM-exception. |
| Then | Apache-2.0. |

Reviewed public-domain dedications and Unicode data terms are also accepted.
`OR` in a license expression permits a choice of alternatives; `AND` preserves
every joined obligation. The retained selection is recorded with the component.

New bundled dependencies under GPL, AGPL, LGPL, MPL, CDDL or other
source-disclosure terms are outside this import policy. A permitted alternative
may be selected for a dual-licensed component. Unknown terms, custom exceptions,
malformed expressions and license changes require review before import.

## Existing components and distributions

The active local crates declare MIT OR Apache-2.0, and the project selects MIT.
Rebuilt `compiler_builtins` also has conjunctive Apache terms with the LLVM
exception; those remain applicable. Inactive sibling source trees retain their
original terms. The policy changes neither existing copyright ownership nor any
component's license.

System libc and C++ libraries retain their provider terms. Their installation as
external dependencies and their inclusion in a runtime bundle are different
distribution arrangements. The inventories describe this project's inputs and
retained notices; they do not establish legal clearance for a particular
downstream distribution.
