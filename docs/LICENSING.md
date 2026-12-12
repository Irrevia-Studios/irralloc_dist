# Select terms for a bundled dependency

Project-owned irralloc source uses the [MIT license](../LICENSE). Before
importing an additional component, identify its declared terms, select a
permitted alternative and retain the applicable notices. Record the choice
and source revision in the dependency inventory.

| Preference | Eligible terms |
| --- | --- |
| First | MIT |
| Next | Reviewed MIT-0, 0BSD, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, BlueOak-1.0.0, BSL-1.0 or other permitted permissive terms |
| Then | Apache-2.0 WITH LLVM-exception |
| Then | Apache-2.0 |

Reviewed public-domain dedications and Unicode data terms can also be
accepted. `OR` permits a selection. `AND` retains all joined terms.
Unknown terms, custom exceptions, malformed expressions and license changes
need review before import. GPL, AGPL, LGPL, MPL, CDDL and other
source-disclosure terms fall outside the policy for newly bundled sources
unless a permitted alternative is available and selected.

## Read the current distribution record

The active local crates select MIT from MIT OR Apache-2.0. The rebuild of
`compiler_builtins` also carries conjunctive Apache terms with the LLVM
exception. Inactive sources retain their original terms and notices.
System C and C++ libraries retain their providers' terms. A separate
system dependency and a bundled runtime put different files into a
distribution. Consult the inventory for the actual payload and retained
terms.
[Third-party notices](../third_party.md) · [Distribution inventory](DISTRIBUTION_LICENSES.md)
