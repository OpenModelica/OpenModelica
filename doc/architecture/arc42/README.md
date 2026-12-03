# OpenModelica Architecture

The architecture description of OpenModelica, following the arc42 template.

1. [Introduction and Goals](01-introduction-and-goals.md)
2. [Architecture Constraints](02-architecture-constraints.md)
3. [Context and Scope](03-context-and-scope.md)
4. [Solution Strategy](04-solution-strategy.md), with the
   [architecture milestones](04-solution-strategy.md#architecture-milestones)
5. [Building Block View](05-building-block-view.md), with the
   [interfaces between the compiler parts](05-building-block-view.md#interfaces-between-the-compiler-parts)
6. [Runtime View](06-runtime-view.md)
7. [Deployment View](07-deployment-view.md)
8. [Cross-cutting Concepts](08-cross-cutting-concepts.md)
9. [Architecture Decisions](09-architecture-decisions.md)
10. [Quality Requirements](10-quality-requirements.md)
11. [Risks and Technical Debts](11-risks-and-technical-debts.md)
12. [Glossary](12-glossary.md)

## A Living Document

This description changes together with the code. It shows two states:

* **Today**: the architecture as it is on `master`. Each statement about
  today must be true for the code on `master`.
* **Target**: the architecture that we want, and the
  [milestones](04-solution-strategy.md#architecture-milestones) that take us
  there. Target statements are marked as such.

Rules:

* A pull request that changes the architecture also changes this description:
  a new crate or package, a changed interface between two building blocks, a
  removed building block, a decision.
* A decision is an [ADR](09-architecture-decisions.md). Open decisions stay in
  the list with the status "Open" until they are decided. A decided ADR is not
  deleted. If a later decision replaces it, its status becomes "Superseded by
  ADR-n".
* When a milestone is reached, move its content from "Target" to "Today" and
  set its status to "Done".
* Diagrams are [Mermaid](https://mermaid.js.org/) in the Markdown files, so
  that they can be reviewed in a diff and GitHub shows them.
* Write for developers who know Modelica, but not necessarily the compiler or
  Rust. Keep the language simple
  ([ASD-STE100](https://www.asd-ste100.org/), as for issues and commits).
* Do not copy what other documents describe in detail. Link to them.

Related documents:

| Document                                                                     | Contents                                                      |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------- |
| [Rust migration plan][migration-plan]                                        | How omc moved from MetaModelica to Rust (the flip), in detail |
| README in [OMCompiler/Compiler](../../../OMCompiler/Compiler)                | How the Rust `omc` is built, and the rules for writing Rust   |
| Onboarding guide in [OMCompiler/Compiler](../../../OMCompiler/Compiler)      | Where the MetaModelica packages went in the Rust crates       |
| [AGENTS.md](../../../AGENTS.md), [CONTRIBUTING.md](../../../CONTRIBUTING.md) | How to contribute                                             |
| [OMNonlinearSolvers DESIGN.md][oms-nls-design]                               | Design of the nonlinear solvers in Rust                       |
| [GBODE architecture][gbode-arch]                                             | Architecture of the stand-alone GBODE ODE solver              |

## About arc42

arc42, the template for documentation of software and system architecture.
Created, maintained and © by Dr. Peter Hruschka, Dr. Gernot Starke and
contributors. See <https://arc42.org>. Licensed under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

[migration-plan]: https://github.com/sjoelund/OpenModelica/blob/4581d872919e14a6a9388557018aa0d05b4638cf/OMCompiler/Compiler/OpenModelica.rs/doc/rust-migration-plan.md
[oms-nls-design]: https://github.com/OpenModelica/OMNonlinearSolvers/blob/main/DESIGN.md
[gbode-arch]: https://github.com/AMIT-HSBI/GBODE/blob/main/docs/architecture/README.md
