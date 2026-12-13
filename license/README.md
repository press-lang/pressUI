# pressUI dependency licences

This directory collects the licence text of every dependency of this
package (per its committed `Cargo.lock`), so redistributors can satisfy
attribution duties without hunting through the cargo registry.

- `INDEX.md` — crate → version → SPDX expression → verbatim texts.
- `crates/<name>-<version>/` — files exactly as shipped in each crate
  (LICENSE/COPYING/NOTICE …). Dual-licensed crates keep *all* their texts.
  Crates shipping no root licence file are fetched from their upstream
  repos (labelled in the index); the few publishing none anywhere use
  clearly-labelled `SPDX-*.template-fallback.txt` canonical texts.
- `tools/generate_licenses.py` — stdlib-only regenerator.

This repo itself: no root LICENSE file in this repo.

## Regenerating

```sh
python3 license/tools/generate_licenses.py          # rewrite this tree
python3 license/tools/generate_licenses.py --check # fail if Cargo.lock drifted (CI)
```

Sources: local cargo registry cache first
(`$CARGO_HOME/registry/src`), falling back to crates.io downloads and
mapped upstream repo files. If a crate yields no licence text the
script exits non-zero rather than guessing.
