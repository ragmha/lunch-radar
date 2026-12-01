# Lunch Radar

A small, read-only MCP server and GitHub Copilot CLI plugin for today's publicly listed lunch menus in Keilaniemi, Espoo. It reads the DOWNSTAIRS TODAY page and exposes structured menu search through two MCP tools.

## What it does

| Tool | Purpose |
| --- | --- |
| `get_todays_menu(restaurant?)` | Return the menu date, restaurants, dishes, sides, and notes. Optionally filter by restaurant name or area. |
| `search_dishes(query)` | Search today's dish names, sides, course names, and notes. A one-letter query such as `G` matches a whole dietary-code token rather than every occurrence of that letter. |

The `downstairs-lunch` skill routes lunch questions to these tools. Menu responses are cached in memory for 10 minutes. The server is read-only: it does not place orders or interact with restaurant accounts. This release uses local stdio; hosted M365 Copilot or Teams integration is not included.

## Install in GitHub Copilot CLI

Requirements: Rust stable (edition 2024) and Cargo.

```powershell
copilot plugin install ragmha/lunch-radar
```

The plugin starts the server using `cargo run --release`, which builds it the first time. To use a local checkout instead:

```powershell
copilot --plugin-dir C:\path\to\lunch-radar
```

## Use with another MCP client

The server uses MCP over stdio. Build and run it with:

```powershell
cargo build --release
cargo run --release
```

Configure another MCP client to launch the built executable (`target/release/lunch-radar.exe` on Windows; `target/release/lunch-radar` on macOS/Linux) as a stdio server.

## Development

```powershell
cargo fmt --check
cargo test
```

Parser tests use a small synthetic HTML fixture embedded in the Rust tests; they do not depend on the live site. The parser fails explicitly if the page no longer contains restaurant cards.

## Disclaimers

- This is an independent, community project. It is not affiliated with, sponsored by, or endorsed by the website operator, any listed restaurant or food-service provider, Microsoft, GitHub, or their affiliates.
- Restaurant, service, and product names are used only to identify menu sources and remain the property of their respective owners. No logos or third-party images are included.
- Menu information is fetched from a public website and may be incomplete, stale, changed, or incorrectly parsed. The website and its content are controlled by their respective operators, not by this project. Check the original source or contact the venue for current information.
- Dietary labels and menu descriptions are informational only, not medical or dietary advice. They do not establish ingredient contents, allergen absence, or cross-contact safety. Confirm directly with the restaurant before relying on them.
- Use this software in accordance with the source website's terms and applicable law. Public availability of menu text does not grant this project rights to republish that content, logos, or images.
- This software is provided "as is," without warranties or guarantees. The authors are not responsible for decisions made using menu results.

## License

This project is licensed under the MIT License; see [LICENSE](LICENSE). The license covers this repository only and does not grant rights to upstream menu content, names, images, or marks.
