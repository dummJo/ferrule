# Ferrule by DummVinci: name, text and mark

Reference for whoever publishes or edits the repository page (About box, topics, social preview, README header).
It records choices. It makes no legal claim about the name or the mark. A program generated from Ferrule does not
inherit this file, the logo or the name (see `docs/NEW-PROGRAM.md`).

## Name

| Use | Text |
| --- | --- |
| Display name | Ferrule by DummVinci |
| Short name | Ferrule (after the full name has appeared once on the page) |
| Repository slug | `dummJo/ferrule` |
| Crate and binary names | Unchanged: `starter-core`, `starter-cli`, `starter`. The generator renames them in a new program. |
| Tagline | A tidy Rust workspace for starting new programs. |

Why "by DummVinci": other projects already use the name Ferrule (crates.io has `ferrule`, `ferrule-core`,
`ferrule-config` and `ferrule-sql`, checked 2026-12-20). Always write the full name in titles and the About box.
Write DummVinci with a capital D and V and no space. Lowercase `dummvinci` is for slugs and identifiers only.

Rules of use:

- Do not publish crates named `ferrule` or `ferrule-*`; the workspace has `publish = false`.
- Do not mark the name or the mark with a trademark symbol, and do not imply an affiliation with the Rust Project, the
  Rust Foundation, GitHub or any other company.
- Do not use the Rust logo, the gear, or Ferris.
- A program made from Ferrule gets its own name. It states "Created from Ferrule by DummVinci" only if its owner wants
  to; the generator adds a plain "Created from `<source-repo>`" line to its README.

## About text for the repository

Description (142 characters):

```text
Rust workspace starter for new programs: core and CLI crates, strict lints, CI. Public repo, proprietary license, written permission required.
```

Website: leave empty.

Topics: `rust`, `cargo-workspace`, `cli`, `scaffolding`, `dummvinci`

Ferrule is a public starter repository, not a GitHub template. Present the copy-based generator in the README; do not
link to or advertise a template button. Turning off the button leaves public clone and fork available and does not
change the license.

Wording that must not appear in the About box, topics, README or release notes: open source (except in the sentence
"not open source"), free to use, MIT, community project, contributions welcome, Rust-only, secure, hardened,
production-ready, any claim that the code or binaries cannot be copied or analyzed, and any number (performance,
users, stars) without a checked source.

## The mark

`assets/ferrule.svg`: three loose copper strands on the left enter a blue crimped sleeve and leave on the right as one
aligned bundle. The story is the name: loose ends gathered into one tidy end. Built from basic shapes (`path` and
`rect`), 128 by 128 viewBox, one file for light and dark pages.

| Part | Colour | Notes |
| --- | --- | --- |
| Sleeve | `#3F7FB8` | A blue in the family of the DummVinci profile palette, tuned to read on white and on `#0d1117` |
| Strands | `#D97757` | Terracotta accent also used in other DummVinci work |
| Crimp line | `#8BB9E3` | Chalk blue from the profile palette; decoration only |

Contrast of the two main colours against the page, computed with the WCAG relative luminance formula: sleeve 4.25:1 on
white and 4.45:1 on `#0d1117`; strands 3.12:1 on white and 6.06:1 on `#0d1117`. Both pass the 3:1 threshold for
graphics (WCAG 1.4.11). The strands against the sleeve are only 1.36:1, so those two are told apart by shape and hue,
not by lightness. Hue-only separation was not tested with a colour-blindness simulator.

Constraints, enforced by `scripts/test_brand_assets.py`: no script, style, text, font, raster image, link or external
reference; the only URL is the SVG namespace; `role="img"` with a title and a description.

Owner of the asset: dummJo (DummVinci). The mark was drawn for this repository. `dummJo/dummvinci_logo` holds no logo
files: on 2026-12-20 its only commit was `9a210dc08232c601ebb89989e1956f9871ff4188`, its only file was `README.md`
(blob `d9b69debfd8d4e8a21ff1dd33c151dc3ddece6fb`, the line `# dummvinci_logo`), and it declared no license. No
DummVinci monogram or wordmark is therefore bundled or imitated here; a footer logo waits until the owner publishes the
artwork, with its path, commit and terms of use, in that repository.
A single look from Jo before the repository goes public is still recommended: no image or trademark search was run.

Rendered check, 2026-12-20: Chrome headless on white and on `#0d1117` at 256, 96 and 32 px. All three parts are
legible at 96 px; at 32 px the strands thin out but the sleeve silhouette stays clear. The rendering on github.com
itself, in light and dark themes, has not been checked.

## README art

`assets/art/` holds eight static SVGs used by the README through `<picture>`: `hero`, `architecture`, `flow` and
`license`, each in a light and a dark variant. Blue denotes the sleeve and terracotta the strands, as in the mark. They
supplement the README text, which is the readable equivalent on narrow screens, and a full-size link sits beside each
image. The files contain no script, no remote reference and no raster image. They are template-only: the generator
lists them by name in `TEMPLATE_ART` and removes them from a new program.
