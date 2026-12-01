# Agent configuration

Development tools read repository guidance through the entry points described
below. `AGENTS.md` contains the canonical instructions. `CLAUDE.md` and
`GEMINI.md` import it; `.github/copilot-instructions.md` supplies the GitHub
Copilot entry point. These paths use exact filename casing.

Use the [offline Kani and Loom commands](VERIFICATION.md#rust-verification-with-kani-and-loom)
for applicable bookkeeping and concurrency changes. `AGENTS.md` defines
when heavy Kani tests require explicit approval.

Gemini CLI loads GEMINI.md as context and supports `@file.md` memory imports.
The root `@AGENTS.md` import follows its
[context-file documentation](https://geminicli.com/docs/cli/gemini-md/).

Gemini Code Assist on GitHub uses a separate repository configuration:
.gemini/config.yaml and .gemini/styleguide.md. Opening a pull request does not
request its help, summary or code review. The review guide focuses on allocator
invariants and refers to the canonical instructions. Its configuration reference
is the Google
[repository review documentation](https://docs.cloud.google.com/gemini/docs/code-review/customize-repo-review).
These GitHub settings do not replace the CLI memory import.
See [the trademark notice](../trademarks.md) for naming and attribution.
