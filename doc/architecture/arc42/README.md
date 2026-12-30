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

## Reading Guide

You do not have to read all chapters. Start with the part for everybody, then
read the part for your role. Risks (R-n) are in
[chapter 11](11-risks-and-technical-debts.md), quality scenarios (QS-n) in
[chapter 10](10-quality-requirements.md).

**Everybody** (about 30 minutes):

* [A Living Document](#a-living-document): the rules for this description.
* [Introduction and Goals](01-introduction-and-goals.md): why, the quality
  goals and the stakeholders.
* [Solution Strategy](04-solution-strategy.md): the principles and the
  milestones.
* [Building Block View](05-building-block-view.md):
  [omc Today](05-building-block-view.md#level-2-omc-today) and the
  [interfaces](05-building-block-view.md#interfaces-between-the-compiler-parts).
* [From MetaModelica-Style Rust to Idiomatic Rust](08-cross-cutting-concepts.md#from-metamodelica-style-rust-to-idiomatic-rust):
  the levels and the rules.
* [Glossary](12-glossary.md), when a word is not clear.

**Frontend developers** (new frontend, instance API):

* Chapter 5: interfaces I1, I2, I4 and I8, and
  [omc Target](05-building-block-view.md#level-2-omc-target).
* Chapter 8:
  [Intermediate Representations](08-cross-cutting-concepts.md#intermediate-representations),
  [Global State and the Compiler Context](08-cross-cutting-concepts.md#global-state-and-the-compiler-context),
  [Errors and Diagnostics](08-cross-cutting-concepts.md#errors-and-diagnostics).
* Chapter 9: [ADR-1](09-architecture-decisions.md#adr-1-path-to-idiomatic-rust),
  [ADR-2](09-architecture-decisions.md#adr-2-compiler-context-instead-of-global-state),
  [ADR-3](09-architecture-decisions.md#adr-3-errors-and-diagnostics) and, most
  important, [ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend).
* Chapter 11:
  [R-1](11-risks-and-technical-debts.md#r-1),
  [R-5](11-risks-and-technical-debts.md#r-5),
  [R-7](11-risks-and-technical-debts.md#r-7).

**Backend developers** (new and old backend):

* Chapter 4: the [milestones](04-solution-strategy.md#architecture-milestones)
  M1, M3 and M4, the role of the new backend (below the milestones), and
  [Code Generation](04-solution-strategy.md#code-generation).
* Chapter 5: interfaces I3, I4 and I5.
* Chapter 8: [Extension Points](08-cross-cutting-concepts.md#extension-points),
  [Data Structures](08-cross-cutting-concepts.md#data-structures),
  [Intermediate Representations](08-cross-cutting-concepts.md#intermediate-representations),
  [Code Generation](08-cross-cutting-concepts.md#code-generation).
* Chapter 9, most important:
  [ADR-4](09-architecture-decisions.md#adr-4-interface-between-frontend-and-backend),
  [ADR-5](09-architecture-decisions.md#adr-5-interface-between-backend-and-code-generators),
  [ADR-6](09-architecture-decisions.md#adr-6-how-building-blocks-are-exchanged),
  [ADR-8](09-architecture-decisions.md#adr-8-order-of-the-redesign); also
  [ADR-11](09-architecture-decisions.md#adr-11-replacing-susan).
* Chapter 10:
  [QS-4](10-quality-requirements.md#qs-4),
  [QS-5](10-quality-requirements.md#qs-5),
  [QS-12](10-quality-requirements.md#qs-12),
  [QS-13](10-quality-requirements.md#qs-13),
  [QS-14](10-quality-requirements.md#qs-14),
  [QS-15](10-quality-requirements.md#qs-15),
  [QS-16](10-quality-requirements.md#qs-16).
* Chapter 11:
  [R-1](11-risks-and-technical-debts.md#r-1),
  [R-2](11-risks-and-technical-debts.md#r-2),
  [R-3](11-risks-and-technical-debts.md#r-3),
  [R-8](11-risks-and-technical-debts.md#r-8),
  [R-16](11-risks-and-technical-debts.md#r-16),
  [R-20](11-risks-and-technical-debts.md#r-20).

**Runtime and solver developers**:

* Chapter 4: [Code Generation](04-solution-strategy.md#code-generation) and
  milestone M5.
* Chapter 5: [Simulation Runtimes](05-building-block-view.md#simulation-runtimes),
  [Runtime Target](05-building-block-view.md#runtime-target), interface I6.
* Chapter 7: [Deployment View](07-deployment-view.md), with
  [Cross-compilation](07-deployment-view.md#cross-compilation).
* Chapter 8:
  [Runtime Model Interface](08-cross-cutting-concepts.md#runtime-model-interface),
  [Migrating a Runtime Algorithm](08-cross-cutting-concepts.md#migrating-a-runtime-algorithm),
  [Code Generation](08-cross-cutting-concepts.md#code-generation).
* Chapter 9, most important:
  [ADR-9](09-architecture-decisions.md#adr-9-runtime-migration-strategy),
  [ADR-10](09-architecture-decisions.md#adr-10-where-runtime-algorithms-live),
  [ADR-11](09-architecture-decisions.md#adr-11-replacing-susan).
* Chapter 11:
  [R-12](11-risks-and-technical-debts.md#r-12),
  [R-13](11-risks-and-technical-debts.md#r-13),
  [R-18](11-risks-and-technical-debts.md#r-18),
  [R-19](11-risks-and-technical-debts.md#r-19),
  [R-22](11-risks-and-technical-debts.md#r-22),
  [R-23](11-risks-and-technical-debts.md#r-23).

**When you work on code generation** (usually backend or runtime developers):
changes usually come from the backend (new content in `SimCode`) or from the
runtime (a new need of the ABI).

* Chapter 4: [Code Generation](04-solution-strategy.md#code-generation) and
  milestone M1.
* Chapter 7: [Deployment View](07-deployment-view.md), with
  [Cross-compilation](07-deployment-view.md#cross-compilation).
* Chapter 8: [Code Generation](08-cross-cutting-concepts.md#code-generation).
* Chapter 9, most important:
  [ADR-11](09-architecture-decisions.md#adr-11-replacing-susan); also
  [ADR-5](09-architecture-decisions.md#adr-5-interface-between-backend-and-code-generators).
* Chapter 11:
  [R-19](11-risks-and-technical-debts.md#r-19),
  [R-20](11-risks-and-technical-debts.md#r-20),
  [R-22](11-risks-and-technical-debts.md#r-22),
  [R-23](11-risks-and-technical-debts.md#r-23).

**Scripting API and client developers** (OMEdit, OMPython, ...):

* Chapter 3: [Technical Context](03-context-and-scope.md#technical-context).
* Chapter 5: interfaces I7 and I9.
* Chapter 6: [Edit a Model in OMEdit](06-runtime-view.md#edit-a-model-in-omedit).
* Chapter 8:
  [Scripting API Results](08-cross-cutting-concepts.md#scripting-api-results),
  [Configuration](08-cross-cutting-concepts.md#configuration-flags-and-settings).
* Chapter 11: [R-6](11-risks-and-technical-debts.md#r-6).

**Build, CI and release**:

* Chapter 2: [Architecture Constraints](02-architecture-constraints.md).
* Chapter 7: [Deployment View](07-deployment-view.md), with
  [Build and CI](07-deployment-view.md#build-and-ci).
* Chapter 9, most important:
  [ADR-12](09-architecture-decisions.md#adr-12-build-with-cargo).
* Chapter 11: [R-21](11-risks-and-technical-debts.md#r-21).

**Researchers and students**:

* Chapter 8: [Extension Points](08-cross-cutting-concepts.md#extension-points).
* Chapter 9: [ADR-6](09-architecture-decisions.md#adr-6-how-building-blocks-are-exchanged).
* Chapter 10:
  [QS-12](10-quality-requirements.md#qs-12),
  [QS-13](10-quality-requirements.md#qs-13),
  [QS-14](10-quality-requirements.md#qs-14),
  [QS-15](10-quality-requirements.md#qs-15),
  [QS-16](10-quality-requirements.md#qs-16).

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
