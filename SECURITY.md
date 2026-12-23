# Security Policy

## Supported Versions

| Version | Supported          |
| ------- | ------------------ |
| 0.1.x   | :white_check_mark: |

## Reporting a Vulnerability

If you discover a security vulnerability, please report it responsibly:

1. **Do not** open a public GitHub issue for security-sensitive reports.
2. [Report it privately on GitHub](https://github.com/dehghandehnaviamin/specquake/security/advisories/new) with a detailed description and reproduction steps.
3. We aim to acknowledge reports within 48 hours.

We appreciate coordinated disclosure and will credit reporters in release notes when appropriate.

## Scope

`specquake` parses local OpenAPI specification files. It does not make network requests during analysis. Security concerns may include:

- Denial of service via maliciously large spec files
- Path traversal when reading user-supplied file paths
- Unsafe content in generated HTML reports when viewing untrusted specs

Please include affected version, platform, and minimal reproduction specs when reporting issues.
