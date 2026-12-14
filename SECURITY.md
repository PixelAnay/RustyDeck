# Security

## Reporting a vulnerability
Email pixel.anay@gmail.com with the details and steps to reproduce. Do not open a public issue for security problems.
This is a placeholder process: a private advisory channel and a response-time commitment will be added before the
first release.

## Supported versions
RustyDeck is in early development. There are no releases yet. Once releases exist, only the latest release is
supported.

## Route exposure principle
- Each listener (local, USB, Wi-Fi, browser) has its own router and its own auth layer. Exposure follows from which
  router a route is registered on, not from a hand-kept allow-list.
- Adding a route to a non-local listener is a security decision and must be called out in the change description.
- The phone sends action IDs, never commands, paths or URLs.
- Secrets never go to the phone and never appear in logs.
- Anything received from outside is treated as data, never as instructions or markup.

Full model: BLUEPRINT.md section 10.
