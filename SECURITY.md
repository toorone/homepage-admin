# Security policy

## Supported versions

Security fixes go into the latest release. Use the `:1` image tag to receive them.

## Reporting a vulnerability

Please report vulnerabilities **privately**, not in a public issue: use
[GitHub's private vulnerability reporting](https://github.com/toorone/homepage-admin/security/advisories/new)
for this repository. Include the version, how to reproduce it, and what an
attacker could do. You should get a reply within a week.

## Deployment model

homepage-admin has **no built-in login**. It is meant to run on a trusted LAN,
behind a reverse proxy that handles authentication (forward-auth such as
Authelia or Authentik), and must never be exposed to the internet directly.
Anyone who can reach it can edit your Homepage configuration.

Within that model the app defends itself against:

- DNS rebinding (every request's `Host` must be in `ALLOWED_HOSTS`);
- cross-site requests (writes need a matching `Origin`/`Referer` and the htmx
  request header);
- leaking secrets (credential fields are masked, raw files and backup diffs
  stay hidden until asked for, and values are never logged).

Reports of ways around these protections are very welcome. "It has no login"
is by design and not a vulnerability.
