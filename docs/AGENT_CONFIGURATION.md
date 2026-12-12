# Repository guidance for development agents

Use the root [AGENTS.md](../AGENTS.md) for the build, validation, attribution
and publication rules. Each tool finds that guidance through its own entry point.

| Tool | Repository entry point |
| --- | --- |
| Codex | [AGENTS.md](../AGENTS.md) |
| Claude Code | [CLAUDE.md](../CLAUDE.md) imports `@AGENTS.md` |
| Gemini CLI | [GEMINI.md](../GEMINI.md) imports `@AGENTS.md` |
| GitHub Copilot | [.github/copilot-instructions.md](../.github/copilot-instructions.md) summarizes the project rules |
| Gemini Code Assist on GitHub | [.gemini/config.yaml](../.gemini/config.yaml) controls GitHub review behavior and [.gemini/styleguide.md](../.gemini/styleguide.md) describes the review scope |

The GitHub review configuration disables automatic help, summaries and code
review when a pull request opens. The CLI uses a separate memory import.
[Gemini CLI context files](https://geminicli.com/docs/cli/gemini-md/) ·
[Gemini Code Assist review configuration](https://docs.cloud.google.com/gemini/docs/code-review/customize-repo-review)

Keep the exact filenames. Use the [Kani and Loom procedures](VERIFICATION.md#rust-verification-with-kani-and-loom)
for applicable bookkeeping and concurrency changes. The canonical instructions
define the approval needed for heavy proof harnesses. Follow the
[trademark notice](../trademarks.md) when naming third-party tools.
