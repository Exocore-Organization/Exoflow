# ExoFlow Project Policy

ExoFlow is an open-source project maintained by the **Exocore Team** and
published under the MIT License. This policy describes how the project is
developed, how contributions are handled, and how to report security issues.

## Open Source and License

- ExoFlow is free and open-source software licensed under the [MIT License](LICENSE).
- You may use, copy, modify, merge, publish, distribute, sublicense, and sell
  copies of the project in accordance with the MIT License.
- By contributing to ExoFlow, you agree that your contributions are licensed
  under the same MIT License.
- ExoFlow is provided "as is", without warranty of any kind.

## Made by Exocore Team

ExoFlow is designed, developed, and maintained by the Exocore Team at
[Exocore-Organization](https://github.com/Exocore-Organization).

## Contributions

- Use GitHub issues for bug reports and feature proposals, and pull requests
  for code or documentation changes.
- Keep changes focused and include tests when changing Rust code.
- Before submitting a pull request, run:

  ```sh
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  ```

- Never commit secrets, API keys, access tokens, private conversation logs, or
  personal user data. Local sessions and build output are ignored by `.gitignore`.
- Be respectful and constructive. Harassment, abuse, or intentionally harmful
  contributions will not be accepted.

## Responsible Use

ExoFlow can read and write files, execute shell commands, and contact external
services through its tools. You are responsible for how you use it:

- Review tool permissions and commands before granting access, especially when
  using `--yes`, `--bypass`, or `--no-permission`.
- Use `--plan` for read-only planning work when appropriate.
- Protect your API keys, credentials, and personal data.
- Follow the terms of service and policies of any model provider, API, website,
  or third-party service you access through ExoFlow.
- Do not use ExoFlow to violate laws, infringe the rights of others, or cause
  harm.

## Security Policy

**Supported versions:** the latest `0.1.x` release receives security fixes.

Please do not report security vulnerabilities in public issues. Report them
privately through GitHub Security Advisories:

<https://github.com/Exocore-Organization/Exoflow/security/advisories/new>

Include a description of the issue, steps to reproduce it, and any relevant
logs or proof of concept. Maintainers will acknowledge the report and coordinate
a fix and disclosure through the advisory.

## Data and Privacy

ExoFlow keeps its configuration, sessions, and memory in a local data directory
(`~/exoflow` by default, or the path set by `EXOFLOW_HOME` or `EXOFLOW_DATA_DIR`).
That local data is not part of this repository and must not be committed.
Outbound requests made by configured model providers, web tools, and MCP servers
are governed by the terms and privacy policies of those third-party services.

## Releases

- ExoFlow uses semantic versioning (`vMAJOR.MINOR.PATCH`).
- Releases are tagged in Git and published on
  [GitHub Releases](https://github.com/Exocore-Organization/Exoflow/releases)
  with release notes and source archives.
- Pre-1.0 releases may change behavior between minor versions.
