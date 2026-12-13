#!/usr/bin/env python3
"""Generate license/ for a Cargo-lock based repo — full licence texts.

Generic version of the press generator (press/license/tools/) without the
press-specific vendored-llvm-sys / system-library sections. Point it at any
repo containing Cargo.lock by placing it at <repo>/license/tools/.

Scope: every registry crate in Cargo.lock, including target-gated crates
(windows-*, objc2-*, wasm-*, android — present in the lock and built on
other platforms; excluding them would under-report). Root-local (path)
packages are the repo's own code and are listed, not collected.

Sources per crate, in order:
  1. local cargo registry src cache ($CARGO_HOME/registry/src) — Cargo.toml
     license/license-file fields + any shipped LICENSE/COPYING/NOTICE files;
  2. crates.io .crate tarball download — same extraction;
  3. upstream repo files mapped in UPSTREAM_CRATE_TEXTS below (crates whose
     tarball ships no licence file — verified per crate, URLs are the exact
     files the projects publish);
  4. canonical texts for the SPDX ids in the crate's own expression, fetched
     from spdx.org, written as SPDX-<ID>.template-fallback.txt with the
     copyright line left to the crate's metadata. Used ONLY where upstream
     publishes no licence file at all (currently: block, dispatch — MIT-only
     crates with no LICENSE file in repo or tarball; and r-efi's
     LGPL-2.1-or-later leg). These are labelled as template fallbacks in
     INDEX.md — they are NOT the crate author's own file.

If a crate yields nothing at all the script exits non-zero rather than
guessing silently. SPDX expressions are verbatim from crate metadata.

Run:  python3 license/tools/generate_licenses.py [--check]
  --check  exit 1 if the on-disk tree differs from generator output (CI).
Env:  CARGO_HOME overrides the registry cache location.
"""
from __future__ import annotations

import io
import os
import re
import shutil
import sys
import tarfile
import tomllib
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve()
LICENSE_DIR = HERE.parent.parent
REPO_ROOT = LICENSE_DIR.parent
LOCK = REPO_ROOT / "Cargo.lock"

LIC_NAME = re.compile(
    r"^(LICENSE|LICENCE|COPYING|COPYRIGHT|NOTICE)([-_.].*)?$|"
    r"^(MIT|Apache-?2\.0|BSD.*|Unlicense|Zlib|Unicode-DFS.*|CC0.*|OFL.*|UFL.*)\.txt$",
    re.IGNORECASE,
)
SKIP_DIRS = {"target", ".git", "node_modules"}


def spdx_of_toml_text(text: str) -> tuple[str, str] | None:
    try:
        data = tomllib.loads(text)
    except Exception:
        return None
    pkg = data.get("package", {})
    if "license" in pkg:
        return ("license", str(pkg["license"]))
    if "license-file" in pkg:
        return ("license-file", str(pkg["license-file"]))
    return None


def find_license_files(base: Path) -> list[Path]:
    out: list[Path] = []
    for p in sorted(base.rglob("*")):
        if any(part in SKIP_DIRS for part in p.parts):
            continue
        if p.is_file() and LIC_NAME.match(p.name) and p.stat().st_size > 0:
            out.append(p)
    out.sort(key=lambda p: (len(p.relative_to(base).parts), str(p)))
    return out


def registry_src_dir(name: str, version: str) -> Path | None:
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    src = cargo_home / "registry" / "src"
    if not src.is_dir():
        return None
    ver_plain = version.split("+")[0]
    for cand in (src.glob(f"*/{name}-{version}"), src.glob(f"*/{name}-{ver_plain}")):
        for hit in cand:
            if hit.is_dir():
                return hit
    return None


def fetch_url(url: str) -> bytes:
    req = urllib.request.Request(url, headers={"User-Agent": "press-license-gen/1"})
    with urllib.request.urlopen(req, timeout=60) as resp:  # noqa: S310 (fixed hosts in this file)
        return resp.read()


def fetch_crate_files(name: str, version: str) -> dict[str, bytes]:
    url = f"https://static.crates.io/crates/{name}/{name}-{version}.crate"
    blob = fetch_url(url)
    files: dict[str, bytes] = {}
    top = f"{name}-{version}/"
    with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tf:
        for m in tf.getmembers():
            if not m.isfile():
                continue
            rel = m.name[len(top):] if m.name.startswith(top) else m.name
            if rel == "Cargo.toml" or LIC_NAME.match(Path(rel).name) or "/" not in rel:
                f = tf.extractfile(m)
                if f is not None:
                    files[rel] = f.read()
    return files


def local_crate_files(crate_dir: Path) -> dict[str, bytes]:
    files: dict[str, bytes] = {}
    for p in find_license_files(crate_dir):
        files[str(p.relative_to(crate_dir))] = p.read_bytes()
    toml = crate_dir / "Cargo.toml"
    orig = crate_dir / "Cargo.toml.orig"
    if toml.is_file():
        files["Cargo.toml"] = toml.read_bytes()
    elif orig.is_file():
        files["Cargo.toml"] = orig.read_bytes()
    return files


def collect_from_files(files: dict[str, bytes]) -> tuple[str, str, dict[str, bytes]]:
    toml_bytes = files.get("Cargo.toml")
    if toml_bytes is None and "Cargo.toml.orig" in files:
        toml_bytes = files["Cargo.toml.orig"]
    lic = spdx_of_toml_text(toml_bytes.decode("utf-8", "replace")) if toml_bytes else None
    lic_files = {
        rel: data
        for rel, data in sorted(files.items())
        if "/" not in rel and LIC_NAME.match(Path(rel).name)
    }
    if not lic_files:
        lic_files = {
            rel: data
            for rel, data in sorted(files.items())
            if LIC_NAME.match(Path(rel).name)
        }
    if lic is None:
        raise ValueError("no license/license-file field in Cargo.toml")
    kind, expr = lic
    if kind == "license-file":
        if expr not in lic_files and expr in files:
            lic_files[expr] = files[expr]
    if not lic_files:
        raise ValueError(f"no licence text files found (declared {kind}={expr})")
    return expr, kind, lic_files


# Crates whose published tarball ships NO licence file at its root (verified
# against the local registry cache + crates.io tarballs). Texts are fetched
# from the upstream repos at the exact files those projects publish.
# Family mappings share the repo-root licence files.
_GH = "https://raw.githubusercontent.com"
def _egui(fname: str) -> list[tuple[str, str]]:
    return [(fname, f"{_GH}/emilk/egui/master/{fname}")]

UPSTREAM_CRATE_TEXTS: dict[tuple[str, str], list[tuple[str, str]]] = {
    # egui workspace (root files; subcrates publish none)
    ("ecolor", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    ("eframe", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    ("egui", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    ("egui-wgpu", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    ("egui-winit", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    ("egui_glow", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    ("emath", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    ("epaint", "0.31.1"): _egui("LICENSE-MIT") + _egui("LICENSE-APACHE"),
    # wgpu workspace: dotted names at repo root / crate dirs use LICENSE.MIT
    ("naga", "24.0.0"): [
        ("LICENSE.MIT", f"{_GH}/gfx-rs/wgpu/trunk/naga/LICENSE.MIT"),
        ("LICENSE.APACHE", f"{_GH}/gfx-rs/wgpu/trunk/naga/LICENSE.APACHE"),
    ],
    ("spirv", "0.3.0+sdk-1.3.268.0"): [
        ("LICENSE", f"{_GH}/gfx-rs/rspirv/master/LICENSE"),
    ],
    # objc2 workspace: triple-licensed where declared so
    ("objc2-obj", ""): [],  # placeholder removed below if unused
    ("block2", "0.5.1"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("dispatch2", "0.3.1"): [
        ("LICENSE-ZLIB.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-ZLIB.txt"),
        ("LICENSE-APACHE.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-APACHE.txt"),
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc-sys", "0.3.5"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2", "0.5.3"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2", "0.6.5"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-app-kit", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-app-kit", "0.3.2"): [
        ("LICENSE-ZLIB.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-ZLIB.txt"),
        ("LICENSE-APACHE.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-APACHE.txt"),
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-encode", "4.1.0"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-cloud-kit", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-contacts", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-core-data", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-core-foundation", "0.3.2"): [
        ("LICENSE-ZLIB.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-ZLIB.txt"),
        ("LICENSE-APACHE.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-APACHE.txt"),
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-core-graphics", "0.3.2"): [
        ("LICENSE-ZLIB.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-ZLIB.txt"),
        ("LICENSE-APACHE.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-APACHE.txt"),
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-core-image", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-core-location", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-foundation", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-io-surface", "0.3.2"): [
        ("LICENSE-ZLIB.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-ZLIB.txt"),
        ("LICENSE-APACHE.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-APACHE.txt"),
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-link-presentation", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-metal", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-quartz-core", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-symbols", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-ui-kit", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-uniform-type-identifiers", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    ("objc2-user-notifications", "0.2.2"): [
        ("LICENSE-MIT.txt", f"{_GH}/madsmtm/objc2/main/LICENSE-MIT.txt"),
    ],
    # gl-rs workspace: single Apache LICENSE at repo root (subdir files are
    # "../LICENSE" pointers; root text is the real file)
    ("gl_generator", "0.14.0"): [
        ("LICENSE", f"{_GH}/brendanzab/gl-rs/master/LICENSE"),
    ],
    ("khronos_api", "3.1.0"): [
        ("LICENSE", f"{_GH}/brendanzab/gl-rs/master/LICENSE"),
    ],
    ("codespan-reporting", "0.11.1"): [
        ("LICENSE", f"{_GH}/brendanzab/codespan/master/LICENSE"),
    ],
    # gpu-alloc / gpu-descriptor: license/ dir at repo root
    ("gpu-alloc", "0.6.2"): [
        ("LICENSE-APACHE", f"{_GH}/zakarumych/gpu-alloc/main/license/APACHE"),
        ("LICENSE-MIT", f"{_GH}/zakarumych/gpu-alloc/main/license/MIT"),
    ],
    ("gpu-alloc-types", "0.3.1"): [
        ("LICENSE-APACHE", f"{_GH}/zakarumych/gpu-alloc/main/license/APACHE"),
        ("LICENSE-MIT", f"{_GH}/zakarumych/gpu-alloc/main/license/MIT"),
    ],
    ("gpu-descriptor", "0.3.2"): [
        ("LICENSE-APACHE", f"{_GH}/zakarumych/gpu-descriptor/master/license/APACHE"),
        ("LICENSE-MIT", f"{_GH}/zakarumych/gpu-descriptor/master/license/MIT"),
    ],
    ("gpu-descriptor-types", "0.2.0"): [
        ("LICENSE-APACHE", f"{_GH}/zakarumych/gpu-descriptor/master/license/APACHE"),
        ("LICENSE-MIT", f"{_GH}/zakarumych/gpu-descriptor/master/license/MIT"),
    ],
    # jni-rs
    ("jni", "0.22.4"): [
        ("LICENSE-MIT", f"{_GH}/jni-rs/jni-rs/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/jni-rs/jni-rs/master/LICENSE-APACHE"),
    ],
    ("jni-macros", "0.22.4"): [
        ("LICENSE-MIT", f"{_GH}/jni-rs/jni-rs/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/jni-rs/jni-rs/master/LICENSE-APACHE"),
    ],
    ("jni-sys-macros", "0.4.1"): [
        ("LICENSE-MIT", f"{_GH}/jni-rs/jni-sys/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/jni-rs/jni-sys/master/LICENSE-APACHE"),
    ],
    ("malloc_buf", "0.0.6"): [
        ("LICENSE", f"{_GH}/SSheldon/malloc_buf/master/LICENSE"),
    ],
    ("clipboard-win", "5.5.0"): [
        ("LICENSE", f"{_GH}/DoumanAsh/clipboard-win/master/LICENSE"),
    ],
    ("profiling", "1.0.18"): [
        ("LICENSE-MIT", f"{_GH}/aclysma/profiling/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/aclysma/profiling/master/LICENSE-APACHE"),
    ],
    ("hexf-parse", "0.2.1"): [
        ("LICENSE", f"{_GH}/lifthrasiir/hexf/master/LICENSE"),
    ],
    ("r-efi", "6.0.0"): [],  # no published files; all legs via SPDX templates
    ("ndk", "0.9.0"): [
        ("LICENSE-MIT", f"{_GH}/rust-mobile/ndk/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/rust-mobile/ndk/master/LICENSE-APACHE"),
    ],
    ("ndk-context", "0.1.1"): [
        ("LICENSE-MIT", f"{_GH}/rust-windowing/android-ndk-rs/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/rust-windowing/android-ndk-rs/master/LICENSE-APACHE"),
    ],
    ("ndk-sys", "0.5.0+25.2.9519653"): [
        ("LICENSE-MIT", f"{_GH}/rust-mobile/ndk/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/rust-mobile/ndk/master/LICENSE-APACHE"),
    ],
    ("ndk-sys", "0.6.0+11769913"): [
        ("LICENSE-MIT", f"{_GH}/rust-mobile/ndk/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/rust-mobile/ndk/master/LICENSE-APACHE"),
    ],
    ("winapi-i686-pc-windows-gnu", "0.4.0"): [
        ("LICENSE-MIT", f"{_GH}/retep998/winapi-rs/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/retep998/winapi-rs/master/LICENSE-APACHE"),
    ],
    ("winapi-x86_64-pc-windows-gnu", "0.4.0"): [
        ("LICENSE-MIT", f"{_GH}/retep998/winapi-rs/master/LICENSE-MIT"),
        ("LICENSE-APACHE", f"{_GH}/retep998/winapi-rs/master/LICENSE-APACHE"),
    ],
}
UPSTREAM_CRATE_TEXTS.pop(("objc2-obj", ""), None)

# SPDX template fallback: only for crates with NO published licence file
# anywhere (verified: no LICENSE* in repo tree). Canonical text from
# spdx.org, clearly named .template-fallback so it can never be mistaken
# for the author's own file. Copyright holder comes from crate metadata.
SPDX_TEMPLATE_FALLBACK: dict[tuple[str, str], list[str]] = {
    ("block", "0.1.6"): ["MIT"],
    ("dispatch", "0.2.0"): ["MIT"],
    ("r-efi", "6.0.0"): ["MIT", "Apache-2.0", "LGPL-2.1-or-later"],
}


def add_template_only_crate(name: str, version: str, expr: str,
                            template_ids: list[str], desired: dict[str, bytes],
                            rows: list[dict], problems: list[str]) -> bool:
    """Crate publishes no licence file anywhere: SPDX templates only."""
    base = f"crates/{name}-{version}"
    names: list[str] = []
    for sid in template_ids:
        fname = f"SPDX-{sid}.template-fallback.txt"
        try:
            data = spdx_template(sid)
        except Exception as e:  # noqa: BLE001
            problems.append(f"{name}-{version}: SPDX template {sid} fetch failed: {e}")
            return False
        header = (
            f"NOTE: canonical {sid} text from spdx.org — this crate publishes\n"
            f"no licence file of its own. Copyright holder per crate metadata.\n\n"
        ).encode()
        desired[f"{base}/{fname}"] = header + data
        names.append(fname)
    rows.append({
        "name": name, "version": version, "spdx": expr, "kind": "license",
        "origin": "SPDX canonical template fallback (crate publishes no licence file)",
        "dir": base, "files": sorted(names),
    })
    print(f"  {name}-{version}: {expr} ({len(names)} file(s), SPDX template fallback)")
    return True


def spdx_template(spdx_id: str) -> bytes:
    # spdx.org JSON API carries licenseText for every id (the .txt endpoint
    # 404s for deprecated ids such as LGPL-2.1-or-later).
    import json as _json
    url = f"https://spdx.org/licenses/{spdx_id}.json"
    data = _json.loads(fetch_url(url).decode("utf-8", "replace"))
    text = data.get("licenseText")
    if not text:
        raise ValueError(f"no licenseText for SPDX id {spdx_id}")
    return text.encode()


def load_lock() -> list[dict]:
    lock = tomllib.loads(LOCK.read_text(encoding="utf-8"))
    return [p for p in lock["package"]]


def main(argv: list[str]) -> int:
    check = "--check" in argv
    cache_dir = LICENSE_DIR / ".gen-cache"
    problems: list[str] = []

    pkgs = load_lock()
    root_local = [p for p in pkgs if p.get("source") is None]
    external = [p for p in pkgs if p.get("source", "").startswith("registry+")]
    other = [
        p for p in pkgs
        if p.get("source") is not None and not p.get("source", "").startswith("registry+")
    ]
    if other:
        problems.append(f"unexpected package sources: {[p['name'] for p in other]}")
    print(f"lock: {len(pkgs)} packages ({len(external)} registry, {len(root_local)} root-local)")
    for p in root_local:
        print(f"  root-local (own code, not collected): {p['name']}-{p['version']}")

    desired: dict[str, bytes] = {}
    rows: list[dict] = []

    def add_crate(name: str, version: str, files: dict[str, bytes], origin: str,
                  extra_template_ids: list[str] | None = None) -> None:
        expr, kind, lic_files = collect_from_files(files)
        base = f"crates/{name}-{version}"
        names: list[str] = []
        for rel, data in lic_files.items():
            dest = f"{base}/{Path(rel).name}" if "/" not in rel else f"{base}/{rel}"
            if dest in desired and desired[dest] != data:
                problems.append(f"{name}-{version}: duplicate differing file {dest}")
            desired[dest] = data
            names.append(Path(rel).name)
        if extra_template_ids:
            for sid in extra_template_ids:
                fname = f"SPDX-{sid}.template-fallback.txt"
                try:
                    data = spdx_template(sid)
                except Exception as e:  # noqa: BLE001
                    problems.append(f"{name}-{version}: SPDX template {sid} fetch failed: {e}")
                    continue
                header = (
                    f"NOTE: canonical {sid} text from spdx.org — this crate publishes\n"
                    f"no licence file of its own. Copyright holder per crate metadata.\n\n"
                ).encode()
                desired[f"{base}/{fname}"] = header + data
                names.append(fname)
        rows.append({
            "name": name, "version": version, "spdx": expr, "kind": kind,
            "origin": origin, "dir": base, "files": sorted(names),
        })
        print(f"  {name}-{version}: {expr} ({len(names)} file(s), {origin})")

    # epaint_default_fonts ships font licences in subdirs, not at root:
    # collect_from_files falls back to any depth, which finds fonts/*.txt.
    for p in sorted(external, key=lambda x: (x["name"], x["version"])):
        name, version = p["name"], p["version"]
        files = None
        origin = ""
        local = registry_src_dir(name, version)
        if local is not None:
            try:
                files = local_crate_files(local)
                origin = "local cargo registry cache"
            except Exception:
                files = None
        if files is None:
            try:
                files = fetch_crate_files(name, version)
                origin = "downloaded from crates.io"
            except Exception as e:  # noqa: BLE001
                problems.append(f"{name}-{version}: download failed: {e}")
                continue
        try:
            add_crate(name, version, files, origin)
        except Exception as e:  # noqa: BLE001
            try:
                files2 = fetch_crate_files(name, version)
                add_crate(name, version, files2, "downloaded from crates.io (retry)")
            except Exception as e2:  # noqa: BLE001
                ups = UPSTREAM_CRATE_TEXTS.get((name, version))
                tmpl = SPDX_TEMPLATE_FALLBACK.get((name, version))
                if tmpl and not ups:
                    # Publishes no licence file anywhere: templates only.
                    expr = None
                    if files and "Cargo.toml" in files:
                        lic = spdx_of_toml_text(files["Cargo.toml"].decode("utf-8", "replace"))
                        expr = lic[1] if lic else None
                    if expr is None:
                        try:
                            lic = spdx_of_toml_text(fetch_crate_files(name, version)["Cargo.toml"].decode("utf-8", "replace"))
                            expr = lic[1] if lic else None
                        except Exception:
                            pass
                    if expr and add_template_only_crate(name, version, expr, tmpl, desired, rows, problems):
                        continue
                    problems.append(f"{name}-{version}: template-only fallback failed")
                elif ups or tmpl:
                    try:
                        extra: dict[str, bytes] = {}
                        for fname, url in ups or []:
                            extra[fname] = fetch_url(url)
                        extra_tmpl = tmpl
                        if files and "Cargo.toml" in files:
                            extra["Cargo.toml"] = files["Cargo.toml"]
                        else:
                            extra["Cargo.toml"] = fetch_crate_files(name, version)["Cargo.toml"]
                        add_crate(
                            name, version, extra,
                            "upstream repo (crate tarball ships no root licence file)"
                            + (" + SPDX template fallback" if extra_tmpl else ""),
                            extra_template_ids=extra_tmpl,
                        )
                    except Exception as e3:  # noqa: BLE001
                        problems.append(f"{name}-{version}: {e}; retry: {e2}; upstream: {e3}")
                else:
                    problems.append(f"{name}-{version}: {e}; retry: {e2}")

    # Post-pass: crates that succeeded from cache but declare extra legs with
    # no published file (r-efi handled above only on failure path; ensure it).
    # (r-efi ships no root file, so it always takes the failure path.)

    desired[".gitignore"] = (
        b"# Licence texts are tracked even where root patterns ignore build artefacts.\n"
        b"!*\n.gen-cache/\n__pycache__/\n"
    )

    # ---- INDEX.md + README.md
    rows.sort(key=lambda r: (r["name"].lower(), r["version"]))
    repo_name = REPO_ROOT.name
    # Own-licence status read from the repo's own manifest (never invented).
    own_manifest = REPO_ROOT / "Cargo.toml"
    own_spdx: str | None = None
    own_note = "no root LICENSE file in this repo"
    if own_manifest.is_file():
        try:
            pkg = tomllib.loads(own_manifest.read_text(encoding="utf-8")).get("package", {})
            if "license" in pkg:
                own_spdx = str(pkg["license"])
                own_note = f"declared in Cargo.toml as `{own_spdx}` (no root LICENSE file in this repo)"
            elif "license-file" in pkg:
                own_note = f"license-file = {pkg['license-file']} in Cargo.toml"
        except Exception:
            pass
    idx_lines = [
        f"# Dependency licences — {repo_name} (Cargo.lock)",
        "",
        "Generated by `tools/generate_licenses.py`. Do not hand-edit; re-run the",
        "script after any `Cargo.lock` change (CI: `--check`).",
        "",
        f"Registry crates: {len(rows)} listed below (includes target-gated crates",
        "present in the lockfile). Plus system libraries under `system/` if any.",
        f"This repo itself: {own_note}.",
        "",
        "| crate | version | SPDX / licence-file | texts | origin |",
        "|---|---|---|---|---|",
    ]
    for r in rows:
        files_list = ", ".join(f"[{fn}]({r['dir']}/{fn})" for fn in sorted(r["files"]))
        idx_lines.append(
            f"| {r['name']} | {r['version']} | {r['spdx']} | {files_list} | {r['origin']} |"
        )
    idx_lines += [
        "",
        "## Non-crate dependencies",
        "",
        "- None beyond the crates above for this repo's own build (no vendored",
        "  copies, no system-library linkage beyond what crates declare).",
        "- Build tools invoked at build time (rustc/cargo, cc) are external",
        "  programs, not linked libraries.",
        "",
        "## Template fallbacks",
        "",
        "Files named `SPDX-*.template-fallback.txt` are canonical SPDX texts",
        "fetched from spdx.org for crates that publish no licence file anywhere",
        "(verified against repo trees). They carry the crate's SPDX id but are",
        "not the author's own file; the copyright holder is in crate metadata.",
        "",
        "## Not included (sibling repos / separate locks)",
        "",
        "- The sibling `press` repo's built-in `pressui/` crate and the `pressUI/`",
        "  plugin are distinct products with distinct locks (D4 in the press",
        "  optimisation plan); each carries its own license/ collection.",
        "- `press-rs-lib` (`press-plugin`) is a path dependency here and is",
        "  listed as root-local above; its own collection lives in that repo.",
        "",
    ]
    desired["INDEX.md"] = ("\n".join(idx_lines) + "\n").encode()

    readme = (
        f"# {repo_name} dependency licences\n\n"
        "This directory collects the licence text of every dependency of this\n"
        "package (per its committed `Cargo.lock`), so redistributors can satisfy\n"
        "attribution duties without hunting through the cargo registry.\n\n"
        "- `INDEX.md` — crate → version → SPDX expression → verbatim texts.\n"
        "- `crates/<name>-<version>/` — files exactly as shipped in each crate\n"
        "  (LICENSE/COPYING/NOTICE …). Dual-licensed crates keep *all* their texts.\n"
        "  Crates shipping no root licence file are fetched from their upstream\n"
        "  repos (labelled in the index); the few publishing none anywhere use\n"
        "  clearly-labelled `SPDX-*.template-fallback.txt` canonical texts.\n"
        "- `tools/generate_licenses.py` — stdlib-only regenerator.\n\n"
        f"This repo itself: {own_note}.\n\n"
        "## Regenerating\n\n"
        "```sh\n"
        "python3 license/tools/generate_licenses.py          # rewrite this tree\n"
        "python3 license/tools/generate_licenses.py --check # fail if Cargo.lock drifted (CI)\n"
        "```\n\n"
        "Sources: local cargo registry cache first\n"
        "(`$CARGO_HOME/registry/src`), falling back to crates.io downloads and\n"
        "mapped upstream repo files. If a crate yields no licence text the\n"
        "script exits non-zero rather than guessing.\n"
    )
    desired["README.md"] = readme.encode()

    if problems:
        print("\nPROBLEMS:", file=sys.stderr)
        for p in problems:
            print(f"  - {p}", file=sys.stderr)

    if check:
        drift = []
        for rel, data in desired.items():
            pth = LICENSE_DIR / rel
            if not pth.is_file() or pth.read_bytes() != data:
                drift.append(rel)
        for base in ("crates", "system"):
            root_dir = LICENSE_DIR / base
            if root_dir.is_dir():
                for pth in sorted(root_dir.rglob("*")):
                    if pth.is_file():
                        rel = str(pth.relative_to(LICENSE_DIR))
                        if rel not in desired:
                            drift.append(f"extra:{rel}")
        for rel in ("INDEX.md", "README.md"):
            pth = LICENSE_DIR / rel
            if not pth.is_file() or pth.read_bytes() != desired[rel]:
                if rel not in drift:
                    drift.append(rel)
        if drift:
            print(f"--check FAILED, drift ({len(drift)}):", file=sys.stderr)
            for d in drift[:40]:
                print(f"  {d}", file=sys.stderr)
            return 1
        if problems:
            return 1
        print("--check OK: license/ matches generator output for current Cargo.lock")
        return 0

    if problems:
        print("Refusing to write an incomplete tree; fix problems above.", file=sys.stderr)
        return 1

    for sub in ("crates", "system"):
        d = LICENSE_DIR / sub
        if d.exists():
            shutil.rmtree(d)
    for rel, data in sorted(desired.items()):
        if rel.startswith("tools/"):
            continue
        dest = LICENSE_DIR / rel
        dest.parent.mkdir(parents=True, exist_ok=True)
        dest.write_bytes(data)
    if cache_dir.exists():
        shutil.rmtree(cache_dir, ignore_errors=True)
    print(f"\nWrote {len(desired)} files under {LICENSE_DIR} for {len(rows)} crates + system libs.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
