# Contributing

感谢你愿意改进这个老机器维护项目。

## Before submitting

1. Confirm that the change targets the verified MateBook D 2018 / MRC-WX0 platform or clearly improves generic, non-hardware-specific code.
2. Never commit firmware dumps, NVRAM backups, EC capture files, logs, serial numbers, product keys, local absolute paths, usernames, or driver binaries.
3. Keep hardware writes inside the documented allowlist and safety range.
4. Explain how the change was tested and list the exact hardware, BIOS, EC, and Windows environment.
5. Run `cargo test --workspace` before opening a pull request.

## Pull requests

- Keep changes focused and small where possible.
- Update the relevant documentation when behavior changes.
- Use sanitized examples only.
- By contributing, you confirm that you have the right to submit the contribution under the repository license.
