# Design documentation

| Document | Read it for |
|---|---|
| [design.md](design.md) | Architecture and design: goals, requirements, structure, behaviour, risks |
| [adr/](adr/) | Architecture decision records: one page per major decision, with its reasons |
| [../README.md](../README.md) | User guide and build instructions |

## Conventions

- `design.md` follows the [arc42](https://arc42.org) template. Its structure diagrams use the
  levels of the [C4 model](https://c4model.com) (context, container, component).
- Quality goals use the characteristics of ISO/IEC 25010.
- Decision records follow Michael Nygard's format: context, decision, consequences. An accepted
  record is not rewritten. When a decision changes, add a new record and mark the old one
  *Superseded by ADR-nnnn*.
- Diagrams are [Mermaid](https://mermaid.js.org) text, which GitHub renders, so they are reviewed
  and versioned like code.

## Keeping it current

Update the documents in the same pull request as the code when you:

- add, remove or rename a module (design.md, section 5)
- add a setting (section 8.4) or a skin (section 8.1)
- change how files are copied, moved or deleted (sections 6 and 11)
- add a dependency or call a new Windows API (sections 2, 3 and 8.6)
