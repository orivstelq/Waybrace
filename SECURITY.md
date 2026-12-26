# Security policy

Security fixes target the latest release line. Upgrade v0.1.0 installations
to v0.2.0 after backing up the ledger. Review [migration](docs/budgets.md)
and [retry behavior](docs/policy.md) before sending billable requests.

Contact the maintainer privately using the contact details on the
[maintainer profile](https://github.com/orivstelq) or private vulnerability
reporting on GitHub when available. Keep sensitive details out of public
issues. Include the affected version, impact and a synthetic reproduction.
Remove credentials, prompts, upstream bodies and database files.

The operator controls host access, DNS and routing configuration, the
system CA trust store, credentials, provider prices, and filesystem backups.
Use a dedicated OS identity, narrow network rules, and owner-only SQLite
storage. The database is plaintext. See [security and deployment](docs/security.md).

Gateway cancellation manages local work and leaves uncertain charges on the
ledger. Exact external provider invoices and physical power-loss durability
are outside the verified scope. Commercial provider behavior is unverified
against live paid services. The release review is an internal engineering
review.
