#!/usr/bin/env python3
"""Verify and build a local Horizon Wii U port recipe."""
import argparse
import json
from pathlib import Path
import subprocess
import sys

import build_supervision
import core
import native
import nightly
import rpx
import source


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", action="version", version=core.VERSION)
    parser.add_argument("--manifest", type=Path, default=source.MANIFEST)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("validate", "assemble", "build"):
        command = commands.add_parser(name)
        command.add_argument("--source", type=Path, required=True)
        command.add_argument("--revision", default="HEAD")
        if name != "validate":
            command.add_argument("--output", type=Path, required=True)
        if name == "build":
            command.add_argument("--fixture", action="store_true", help="build a separate hosted demo for Cemu testing")
        if name == "assemble":
            command.add_argument("--diagnostic", action="store_true")
    for name in ("build-game", "build-hosted"):
        game = commands.add_parser(name)
        game.add_argument("--assembly", type=Path, required=True)
        game.add_argument("--inputs", type=Path, required=True)
        game.add_argument("--output", type=Path, required=True)
        game.add_argument("--resources", type=Path)
        game.add_argument("--resource-manifest", type=Path)
    for name in ("assemble-hosted-nightly", "build-hosted-nightly"):
        candidate = commands.add_parser(name)
        candidate.add_argument("--source", type=Path, required=True)
        candidate.add_argument("--inputs", type=Path, required=True)
        candidate.add_argument("--output", type=Path, required=True)
        candidate.add_argument("--nightly-manifest", type=Path, default=nightly.MANIFEST)
        if name == "build-hosted-nightly":
            candidate.add_argument("--resources", type=Path)
            candidate.add_argument("--resource-manifest", type=Path)
            candidate.add_argument("--mod", dest="mods", action="append", type=Path, default=[],
                                   help="statically link a trusted native-mod .hmod package or directory")
    resources = commands.add_parser("inventory-resources")
    resources.add_argument("root", type=Path)
    resources.add_argument("--output", type=Path, required=True)
    verify = commands.add_parser("verify-output")
    verify.add_argument("record", type=Path)
    code_heap = commands.add_parser("inspect-code-heap", help="measure the RPX against the observed Aroma code heap")
    code_heap.add_argument("rpx", type=Path)
    raw_argv = list(sys.argv[1:] if argv is None else argv)
    args = parser.parse_args(raw_argv)
    try:
        if sys.platform == "linux" and args.command in (
            "assemble", "build", "build-game", "build-hosted",
            "assemble-hosted-nightly", "build-hosted-nightly",
        ):
            build_supervision.guard(__file__, raw_argv, [args.output])
        if args.command == "verify-output":
            record = core.parse_json(args.record.read_bytes())
            directory = args.record.resolve().parent
            core.verify_outputs(record, directory)
            if "code_heap" in record:
                actual = rpx.read_code_heap(
                    directory / native.HOSTED_PACKAGES[0],
                    legacy_text_only="stored_relocation_bytes" not in record["code_heap"],
                )
                if actual != record["code_heap"]:
                    raise ValueError("Aroma code heap report differs from the RPX")
                rpx.require_aroma_fit(actual)
            print("RPX and WUHB hashes verified.")
        elif args.command == "inspect-code-heap":
            report = rpx.read_code_heap(args.rpx)
            print(json.dumps(report, indent=2), flush=True)
            rpx.require_aroma_fit(report)
        elif args.command == "inventory-resources":
            print(core.inspect_resources(args.root, args.output))
        else:
            recipe, fingerprint = source.read_recipe(args.manifest)
            if args.command in ("build-game", "build-hosted", "build-hosted-nightly"):
                if bool(args.resources) != bool(args.resource_manifest):
                    raise ValueError("provide both --resources and --resource-manifest")
                asset_hash = None
                if args.resources:
                    asset_hash = native.verify_resources(args.resources, args.resource_manifest)
                if args.command == "build-hosted-nightly":
                    print(nightly.assemble(args.source.resolve(), args.inputs.resolve(), args.output,
                                           recipe, fingerprint, build=True, resources_hash=asset_hash,
                                           manifest_path=args.nightly_manifest.resolve(),
                                           native_mod_paths=args.mods))
                else:
                    print(native.build_game(recipe, fingerprint, args.assembly.resolve(),
                                            args.inputs.resolve(), args.output, asset_hash,
                                            integrated=args.command == "build-hosted"))
            elif args.command == "assemble-hosted-nightly":
                print(nightly.assemble(args.source.resolve(), args.inputs.resolve(),
                                       args.output, recipe, fingerprint,
                                       manifest_path=args.nightly_manifest.resolve()))
            elif args.command == "assemble":
                print(source.assemble(args.source, args.revision, recipe, fingerprint,
                                      args.output, args.diagnostic))
            else:
                core.verify_source(args.source, args.revision, recipe["upstream"])
                source.native_files(recipe, core.ROOT)
                patches = core.ROOT / "patches" / recipe["upstream"]["commit"]
                for item in [*recipe["series"], recipe["diagnostic"]]:
                    source.checked_bytes(patches, item["file"], item["sha256"])
                source.checked_bytes(core.ROOT, native.INPUTS_FILE, recipe["inputs_sha256"])
                if args.command == "build":
                    print(core.build(recipe, fingerprint, args.output, args.fixture))
                else:
                    print(f"Verified local recipe {fingerprint}, exact upstream pin and patch hashes.")
    except subprocess.CalledProcessError as err:
        print(f"Builder failed (exit {err.returncode}): {err.cmd[0]}", file=sys.stderr)
        if err.stderr:
            print(err.stderr.decode(errors="replace").strip(), file=sys.stderr)
        return 1
    except (OSError, ValueError, KeyError, TypeError) as err:
        print(f"Builder failed: {err}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
