"""Compile-time static linking for trusted Horizon `kind = "native-mod"` `.hmod` packages.

Extracts verified `.hmod` archives (or unpacked mod directories), validates their
`horizon-mod.toml` + `Cargo.toml` metadata, renders `native_mod_entry.rs.template`
for static registration into `horizon-wiiu-loading-app`, and injects path
dependencies into the generated Cafe Cargo manifest.
"""
from __future__ import annotations

from dataclasses import dataclass
from pathlib import Path, PurePosixPath
import re
import shutil
import tomllib
import zipfile

from core import digest, file_digest

MOD_ID_RE = re.compile(r"^[a-z][a-z0-9_-]{0,63}$")
CRATE_IDENT_RE = re.compile(r"^[A-Za-z_][A-Za-z0-9_-]*$")


@dataclass(frozen=True)
class NativeModSpec:
    mod_id: str
    version: str
    crate_name: str
    rust_ident: str
    hooks_fn: str
    source_path: Path
    sha256: str


def _safe_extract_zip(archive_path: Path, dest: Path) -> None:
    dest_resolved = dest.resolve()
    with zipfile.ZipFile(archive_path, "r") as zf:
        for info in zf.infolist():
            member = PurePosixPath(info.filename)
            if member.is_absolute() or ".." in member.parts:
                raise ValueError(f"unsafe path in .hmod archive {archive_path.name}: {info.filename}")
            target = (dest_resolved / Path(*member.parts)).resolve()
            if target != dest_resolved and dest_resolved not in target.parents:
                raise ValueError(f"path escapes staging directory: {info.filename}")
            if info.is_dir():
                target.mkdir(parents=True, exist_ok=True)
            else:
                target.parent.mkdir(parents=True, exist_ok=True)
                with zf.open(info, "r") as src, target.open("wb") as dst:
                    shutil.copyfileobj(src, dst)


def inspect_native_mod(mod_path: Path, extract_root: Path | None = None) -> tuple[NativeModSpec, Path]:
    """Validate a `.hmod` archive or unpacked directory as a `native-mod` source package."""
    mod_path = Path(mod_path).resolve()
    if not mod_path.exists():
        raise ValueError(f"native mod path does not exist: {mod_path}")

    if mod_path.is_file():
        mod_hash = file_digest(mod_path)
        if not zipfile.is_zipfile(mod_path):
            raise ValueError(f"native mod file is not a valid .hmod zip archive: {mod_path}")
        if extract_root is None:
            raise ValueError("extract_root is required when staging a .hmod archive")
        staged = extract_root / mod_path.stem
        if staged.exists():
            shutil.rmtree(staged)
        staged.mkdir(parents=True, exist_ok=True)
        _safe_extract_zip(mod_path, staged)
    else:
        staged = mod_path
        manifest_bytes = (staged / "horizon-mod.toml").read_bytes() if (staged / "horizon-mod.toml").is_file() else b""
        cargo_bytes = (staged / "Cargo.toml").read_bytes() if (staged / "Cargo.toml").is_file() else b""
        mod_hash = digest(manifest_bytes + b"\0" + cargo_bytes)

    mod_toml_path = staged / "horizon-mod.toml"
    cargo_toml_path = staged / "Cargo.toml"
    if not mod_toml_path.is_file():
        raise ValueError(f"missing horizon-mod.toml in native mod: {mod_path}")
    if not cargo_toml_path.is_file():
        raise ValueError(
            f"missing Cargo.toml in {mod_path} (only source `native-mod` packages can be statically linked)"
        )

    mod_meta = tomllib.loads(mod_toml_path.read_text(encoding="utf-8"))
    cargo_meta = tomllib.loads(cargo_toml_path.read_text(encoding="utf-8"))

    pkg = mod_meta.get("mod", mod_meta)
    mod_id = str(pkg.get("id", "")).strip()
    version = str(pkg.get("version", cargo_meta.get("package", {}).get("version", "0.0.0"))).strip()
    kind = str(pkg.get("kind", "native-mod")).strip()
    if kind not in ("native-mod", "native"):
        raise ValueError(f"mod {mod_id or mod_path.name} has kind={kind!r}, expected 'native-mod'")
    if not MOD_ID_RE.match(mod_id):
        raise ValueError(f"invalid native mod id: {mod_id!r}")

    crate_name = str(cargo_meta.get("package", {}).get("name", "")).strip()
    if not CRATE_IDENT_RE.match(crate_name):
        raise ValueError(f"invalid Cargo package name in {mod_id}: {crate_name!r}")
    rust_ident = crate_name.replace("-", "_")
    hooks_fn = str(pkg.get("hooks", f"{rust_ident}::hooks")).strip()

    spec = NativeModSpec(
        mod_id=mod_id,
        version=version,
        crate_name=crate_name,
        rust_ident=rust_ident,
        hooks_fn=hooks_fn,
        source_path=mod_path,
        sha256=mod_hash,
    )
    return spec, staged


def resolve_registry_entry(mod_arg: str, registry_dir: Path | None = None, game_version: str = "26.3") -> dict:
    """Look up a `native-mod` entry from a local `horizon-mods` registry checkout."""
    if registry_dir is None:
        raise ValueError(f"native mod path not found and no --mod-registry provided: {mod_arg}")
    toml_path = Path(registry_dir) / "mods" / f"{mod_arg}.toml"
    if not toml_path.is_file():
        raise ValueError(f"mod '{mod_arg}' not found in registry {registry_dir}")
    data = tomllib.loads(toml_path.read_text(encoding="utf-8"))
    kind = data.get("kind", "")
    if kind != "native-mod":
        raise ValueError(f"registry mod '{mod_arg}' has kind={kind!r}; only 'native-mod' can be statically linked")
    versions = data.get("versions", [])
    matching = [v for v in versions if v.get("game") == game_version] or versions
    if not matching:
        raise ValueError(f"registry mod '{mod_arg}' has no versions for Minecraft {game_version}")
    latest = matching[-1]
    return {
        "id": mod_arg,
        "kind": kind,
        "version": latest.get("version", ""),
        "game": latest.get("game", game_version),
        "file": latest.get("file", ""),
        "sha256": latest.get("sha256", ""),
    }


def render_native_mod_entry(template_text: str, specs: list[NativeModSpec], build_id: str) -> str:
    """Render `crates/horizon-client/src/native_mod_entry.rs.template` for static linking."""
    entries_lines = "\n".join(
        f'        "{s.mod_id}" => {s.hooks_fn},' for s in specs
    )
    built_lines = "\n".join(
        f'    mod_api::__private::native::BuiltMod {{ id: "{s.mod_id}", version: "{s.version}" }},'
        for s in specs
    )
    rendered = template_text
    rendered = rendered.replace("/* MOD_ENTRIES */", entries_lines)
    rendered = rendered.replace("/* MOD_SLOTS */", "")
    rendered = rendered.replace("/* MOD_REDIRECTS */", "")
    rendered = rendered.replace("/* BUILT_MODS */", built_lines)
    rendered = rendered.replace("/* NATIVE_BUILD */", build_id)
    return rendered


def stage_native_mods(
    directory: Path,
    staged_source: Path,
    mod_paths: list[Path],
    manifest_path: Path,
    build_id: str = "wiiu-static",
) -> list[dict]:
    """Stage native-mod `.hmod` crates, generate static entry shim, and update Cargo.toml."""
    if not mod_paths:
        return []
    mods_root = directory / "native-mods"
    mods_root.mkdir(parents=True, exist_ok=True)
    specs: list[NativeModSpec] = []
    staged_dirs: list[Path] = []
    seen_ids: set[str] = set()
    for raw in mod_paths:
        spec, crate_dir = inspect_native_mod(Path(raw), extract_root=mods_root)
        if spec.mod_id in seen_ids:
            raise ValueError(f"duplicate native mod id: {spec.mod_id}")
        seen_ids.add(spec.mod_id)
        specs.append(spec)
        staged_dirs.append(crate_dir)

    template_path = staged_source / "crates/horizon-client/src/native_mod_entry.rs.template"
    if not template_path.is_file():
        raise ValueError(f"upstream native_mod_entry.rs.template not found at {template_path}")
    rendered = render_native_mod_entry(template_path.read_text(encoding="utf-8"), specs, build_id)
    generated_rs = mods_root / "generated_native_mods.rs"
    generated_rs.write_text(rendered, encoding="utf-8")

    # Append path dependencies to the generated Cargo manifest.
    manifest_text = manifest_path.read_text(encoding="utf-8")
    dep_lines = [
        f'{spec.crate_name} = {{ path = "{crate_dir.as_posix()}" }}'
        for spec, crate_dir in zip(specs, staged_dirs)
    ]
    marker = "[dependencies]\n"
    if marker not in manifest_text:
        raise ValueError(f"generated Cargo.toml missing [dependencies]: {manifest_path}")
    manifest_text = manifest_text.replace(marker, marker + "\n".join(dep_lines) + "\n", 1)
    manifest_path.write_text(manifest_text, encoding="utf-8")

    return [
        {
            "id": s.mod_id,
            "version": s.version,
            "crate_name": s.crate_name,
            "hooks": s.hooks_fn,
            "sha256": s.sha256,
            "generated_entry": str(generated_rs),
        }
        for s in specs
    ]
