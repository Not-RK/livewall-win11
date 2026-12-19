---
description: Hard workspace rule requiring explicit user target selection before running any build or CI workflow.
---

# Hard Build Rule (Windows / Linux Target Approval)

Before starting **any** build — including `cargo build --release`, Inno Setup packaging, GitHub Actions CI workflows, or GitHub releases — the agent **MUST ask the user first** and wait for their explicit target selection:

1. **Windows + Linux** (`target=both`)
2. **Only Linux** (`target=linux`)
3. **Only Windows** (`target=windows`)

## Enforcement Rules
- **Never** run or dispatch a build without explicit user approval in the current request.
- Trigger GitHub Actions selectively using `gh workflow run build.yml -f target=<both|linux|windows>` once the user picks an option.
- Do not install or launch freshly built executables automatically on the user's machine unless explicitly requested.
