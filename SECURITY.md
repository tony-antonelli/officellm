# Security policy

## Reporting a vulnerability

Report vulnerabilities privately, never in a public issue or pull request:

- on GitHub, through **Security → Report a vulnerability** in this repository, or
- by email to support@officellm.vn with the subject "Security".

Include what is affected (desktop app, the API at `api.officellm.vn`, or the update channel), the steps to
reproduce, and the impact you expect. We reply within 5 working days and keep you informed until the issue is
fixed. Please give us a reasonable time to release a fix before you disclose the issue publicly.

## Supported versions

Only the latest release of the desktop app and the current production API receive security fixes. The app
updates itself, so the fix reaches users through the normal update channel.

## Out of scope

- Findings that need an already compromised machine or a malicious agent CLI installed by the user
- Rate limits, missing security headers or best-practice notes with no demonstrated impact
- Third-party services the app talks to, such as the agent CLIs or GitHub and Google sign-in
