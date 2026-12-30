#!/usr/bin/env python3
"""Package a decoupled Horizon Wii U engine RPX as an installable WUP zip archive.

Measures the RPX's uncompressed .text + relocations, computes dynamic cos.xml
max_codesize = round_up_4MiB(uncompressed_text + relocations + 4 MiB) <= 0x0E000000,
generates app.xml / cos.xml / meta.xml + TGA boot images, invokes NUSPacker.jar
from its directory (auto-reading local encryptKeyWith — never reading or printing
key contents), and outputs horizon-engine-<version>-wup.zip plus metadata JSON.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import zipfile
import zlib

MIB = 1024 * 1024
FOUR_MIB = 4 * MIB
MAX_CODESIZE_CEILING = 0x0E000000  # 224 MiB

SHT_RELA = 4
SHT_REL = 9
SHT_RPL_FILEINFO = 0x80000004
SHF_ALLOC = 0x2
SHF_EXECINSTR = 0x4
SHF_RPL_DEFLATED = 0x08000000

DEFAULT_TITLE_IDS = {
    "26.4.1": ("00050000104D4301", "WUP-P-MC41", "Horizon 26.4.1"),
    "26.3": ("00050000104D4302", "WUP-P-MC30", "Horizon 26.3"),
}


def compute_max_codesize(rpx_path: Path, code_heap_json: Path | None = None) -> tuple[int, dict]:
    """Return (max_codesize_bytes, metrics_dict).

    CafeOS shifts .text top-down from 0x0E000000 by (0x0E000000 - max_codesize),
    so max_codesize must be >= 0x02000000 + uncompressed_text + margin so .text
    stays strictly below the 0x0E000000 IBAT limit (while maximizing free RAM).
    """
    if code_heap_json and code_heap_json.is_file():
        data = json.loads(code_heap_json.read_text(encoding="utf-8"))
        text_bytes = int(data.get("expanded_executable_bytes", 0))
        reloc_bytes = int(data.get("stored_relocation_bytes", 0))
        if text_bytes > 0:
            raw = text_bytes + reloc_bytes + FOUR_MIB
            # Place .text at least 4 MiB below 0x0E000000 (IBAT limit).
            min_for_ibat = 0x02000000 + text_bytes + FOUR_MIB
            needed = max(raw, min_for_ibat)
            rounded = ((needed + FOUR_MIB - 1) // FOUR_MIB) * FOUR_MIB
            if rounded > MAX_CODESIZE_CEILING:
                raise SystemExit(
                    f"Required code heap 0x{rounded:08X} exceeds ceiling 0x{MAX_CODESIZE_CEILING:08X}"
                )
            return rounded, {
                "uncompressed_text_bytes": text_bytes,
                "relocation_bytes": reloc_bytes,
                "safety_margin_bytes": FOUR_MIB,
                "raw_total_bytes": raw,
                "max_codesize_bytes": rounded,
                "max_codesize_hex": f"{rounded:08X}",
            }

    # Direct big-endian ELF32/RPL section header parse fallback
    blob = rpx_path.read_bytes()
    if blob[:4] != b"\x7fELF":
        raise SystemExit(f"Not an ELF/RPL file: {rpx_path}")
    e_shoff = struct.unpack_from(">I", blob, 0x20)[0]
    e_shentsize, e_shnum = struct.unpack_from(">HH", blob, 0x2E)
    text_bytes = 0
    reloc_bytes = 0
    for i in range(e_shnum):
        off = e_shoff + i * e_shentsize
        _name, sh_type, sh_flags, _addr, sh_offset, sh_size = struct.unpack_from(">IIIIII", blob, off)
        if sh_flags & SHF_RPL_DEFLATED and sh_size >= 4:
            expanded = struct.unpack_from(">I", blob, sh_offset)[0]
        else:
            expanded = sh_size
        if (sh_flags & SHF_ALLOC) and (sh_flags & SHF_EXECINSTR):
            text_bytes += expanded
        elif sh_type in (SHT_REL, SHT_RELA):
            reloc_bytes += sh_size

    raw = text_bytes + reloc_bytes + FOUR_MIB
    rounded = ((raw + FOUR_MIB - 1) // FOUR_MIB) * FOUR_MIB
    if rounded > MAX_CODESIZE_CEILING:
        raise SystemExit(
            f"Computed max_codesize 0x{rounded:08X} exceeds ceiling 0x{MAX_CODESIZE_CEILING:08X}"
        )
    return rounded, {
        "uncompressed_text_bytes": text_bytes,
        "relocation_bytes": reloc_bytes,
        "safety_margin_bytes": FOUR_MIB,
        "raw_total_bytes": raw,
        "max_codesize_bytes": rounded,
        "max_codesize_hex": f"{rounded:08X}",
    }


def write_uncompressed_tga(png_path: Path, tga_path: Path, size: tuple[int, int], bpp: int) -> None:
    from PIL import Image

    img = Image.open(png_path).convert("RGBA" if bpp == 32 else "RGB")
    if img.size != size:
        img = img.resize(size, Image.Resampling.LANCZOS)
    # CafeOS/Wii U Menu TGA loader requires bottom-left origin (descriptor 0x08 / 0x00).
    img = img.transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    w, h = img.size
    header = struct.pack(
        "<BBBHHBHHHHBB",
        0, 0, 2, 0, 0, 0, 0, 0, w, h, bpp,
        8 if bpp == 32 else 0,
    )
    raw = img.tobytes()
    out = bytearray(len(raw))
    if bpp == 32:
        out[0::4] = raw[2::4]
        out[1::4] = raw[1::4]
        out[2::4] = raw[0::4]
        out[3::4] = raw[3::4]
    else:
        out[0::3] = raw[2::3]
        out[1::3] = raw[1::3]
        out[2::3] = raw[0::3]
    tga_footer = b"\x00" * 8 + b"TRUEVISION-XFILE.\x00"
    tga_path.write_bytes(header + bytes(out) + tga_footer)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fp:
        for chunk in iter(lambda: fp.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True, help="Engine Minecraft version (e.g. 26.4.1 or 26.3)")
    parser.add_argument("--rpx", type=Path, required=True, help="Path to built horizon-engine-<ver>.rpx")
    parser.add_argument("--code-heap-json", type=Path, default=None)
    parser.add_argument("--out-zip", type=Path, required=True)
    parser.add_argument("--meta-json", type=Path, default=None, help="Optional JSON summary output")
    parser.add_argument("--tools-dir", type=Path, required=True, help="Directory containing NUSPacker.jar & encryptKeyWith")
    parser.add_argument("--boot-assets", type=Path, default=None, help="Directory with iconTex.png, bootTvTex.png, bootDrcTex.png")
    parser.add_argument("--title-id", default=None)
    parser.add_argument("--product-code", default=None)
    parser.add_argument("--title-version", type=int, default=0)
    args = parser.parse_args()

    default_tid, default_prod, default_name = DEFAULT_TITLE_IDS.get(
        args.version, ("00050000104D4399", "WUP-P-MCHZ", f"Horizon {args.version}")
    )
    tid_hex = (args.title_id or default_tid).upper()
    prod_code = args.product_code or default_prod
    short_name = default_name
    long_name = default_name
    title_ver_hex = f"{args.title_version:04X}"

    nuspacker_jar = args.tools_dir / "NUSPacker.jar"
    if not nuspacker_jar.is_file():
        raise SystemExit(f"NUSPacker.jar not found in {args.tools_dir}")

    max_codesize, metrics = compute_max_codesize(args.rpx, args.code_heap_json)
    max_codesize_hex = f"{max_codesize:08X}"
    rpx_name = args.rpx.name

    with tempfile.TemporaryDirectory(prefix=f"wup_pack_{args.version}_") as tmp_str:
        tmp = Path(tmp_str)
        in_dir = tmp / "in"
        out_dir = tmp / "out"
        for sub in ("code", "content", "meta"):
            (in_dir / sub).mkdir(parents=True, exist_ok=True)
        out_dir.mkdir(parents=True, exist_ok=True)

        shutil.copy2(args.rpx, in_dir / "code" / rpx_name)
        (in_dir / "content" / ".keep").write_bytes(b"horizon-engine")

        (in_dir / "code" / "app.xml").write_text(f"""<?xml version="1.0" encoding="utf-8"?>
<app type="complex" access="777">
  <version type="unsignedInt" length="4">1</version>
  <os_version type="hexBinary" length="8">000500101000400A</os_version>
  <title_id type="hexBinary" length="8">{tid_hex}</title_id>
  <title_version type="hexBinary" length="2">{title_ver_hex}</title_version>
  <sdk_version type="unsignedInt" length="4">20811</sdk_version>
  <app_type type="hexBinary" length="4">80000000</app_type>
  <group_id type="hexBinary" length="4">00004D43</group_id>
  <os_mask type="hexBinary" length="32">0000000000000000000000000000000000000000000000000000000000000000</os_mask>
</app>
""", encoding="utf-8", newline="\n")

        (in_dir / "code" / "cos.xml").write_text(f"""<?xml version="1.0" encoding="utf-8"?>
<app type="complex" access="777">
  <version type="unsignedInt" length="4">1</version>
  <cmdFlags type="unsignedInt" length="4">0</cmdFlags>
  <argstr type="string" length="4096">{rpx_name}</argstr>
  <avail_size type="hexBinary" length="4">00000000</avail_size>
  <codegen_size type="hexBinary" length="4">00000000</codegen_size>
  <codegen_core type="hexBinary" length="4">00000001</codegen_core>
  <max_size type="hexBinary" length="4">40000000</max_size>
  <max_codesize type="hexBinary" length="4">{max_codesize_hex}</max_codesize>
  <permissions type="complex">
    <p0 type="complex">
      <group type="unsignedInt" length="4">1</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p0>
    <p1 type="complex">
      <group type="unsignedInt" length="4">3</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p1>
    <p2 type="complex">
      <group type="unsignedInt" length="4">9</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p2>
    <p3 type="complex">
      <group type="unsignedInt" length="4">12</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p3>
    <p4 type="complex">
      <group type="unsignedInt" length="4">11</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p4>
    <p5 type="complex">
      <group type="unsignedInt" length="4">13</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p5>
    <p6 type="complex">
      <group type="unsignedInt" length="4">14</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p6>
    <p7 type="complex">
      <group type="unsignedInt" length="4">15</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p7>
    <p8 type="complex">
      <group type="unsignedInt" length="4">16</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p8>
    <p9 type="complex">
      <group type="unsignedInt" length="4">17</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p9>
    <p10 type="complex">
      <group type="unsignedInt" length="4">18</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p10>
    <p11 type="complex">
      <group type="unsignedInt" length="4">19</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p11>
    <p12 type="complex">
      <group type="unsignedInt" length="4">20</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p12>
    <p13 type="complex">
      <group type="unsignedInt" length="4">21</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p13>
    <p14 type="complex">
      <group type="unsignedInt" length="4">22</group>
      <mask type="hexBinary" length="8">FFFFFFFFFFFFFFFF</mask>
    </p14>
  </permissions>
  <default_stack0_size type="hexBinary" length="4">00000000</default_stack0_size>
  <default_stack1_size type="hexBinary" length="4">00000000</default_stack1_size>
  <default_stack2_size type="hexBinary" length="4">00000000</default_stack2_size>
  <default_redzone0_size type="hexBinary" length="4">00000000</default_redzone0_size>
  <default_redzone1_size type="hexBinary" length="4">00000000</default_redzone1_size>
  <default_redzone2_size type="hexBinary" length="4">00000000</default_redzone2_size>
  <exception_stack0_size type="hexBinary" length="4">00001000</exception_stack0_size>
  <exception_stack1_size type="hexBinary" length="4">00001000</exception_stack1_size>
  <exception_stack2_size type="hexBinary" length="4">00001000</exception_stack2_size>
</app>
""", encoding="utf-8", newline="\n")

        langs = ("ja", "en", "fr", "de", "it", "es", "zhs", "ko", "nl", "pt", "ru", "zht")
        lang_xml = "\n".join(
            [f'  <longname_{l} type="string" length="512">{long_name}</longname_{l}>' for l in langs]
            + [f'  <shortname_{l} type="string" length="256">{short_name}</shortname_{l}>' for l in langs]
            + [f'  <publisher_{l} type="string" length="256">MegaBytesMe</publisher_{l}>' for l in langs]
        )
        addon_xml = "\n".join(
            f'  <add_on_unique_id{i} type="hexBinary" length="4">00000000</add_on_unique_id{i}>'
            for i in range(32)
        )
        (in_dir / "meta" / "meta.xml").write_text(f"""<?xml version="1.0" encoding="utf-8"?>
<menu type="complex" access="777">
  <version type="unsignedInt" length="4">1</version>
  <product_code type="string" length="32">{prod_code}</product_code>
  <content_platform type="string" length="32">WUP</content_platform>
  <company_code type="string" length="8">0001</company_code>
  <mastering_date type="string" length="32"></mastering_date>
  <logo_type type="unsignedInt" length="4">0</logo_type>
  <app_launch_type type="hexBinary" length="4">00000000</app_launch_type>
  <invisible_flag type="hexBinary" length="4">00000001</invisible_flag>
  <no_managed_flag type="hexBinary" length="4">00000000</no_managed_flag>
  <no_event_log type="hexBinary" length="4">00000000</no_event_log>
  <no_icon_database type="hexBinary" length="4">00000000</no_icon_database>
  <launching_flag type="hexBinary" length="4">00000004</launching_flag>
  <install_flag type="hexBinary" length="4">00000000</install_flag>
  <closing_msg type="unsignedInt" length="4">1</closing_msg>
  <title_version type="unsignedInt" length="4">{args.title_version}</title_version>
  <title_id type="hexBinary" length="8">{tid_hex}</title_id>
  <group_id type="hexBinary" length="4">00004D43</group_id>
  <boss_id type="hexBinary" length="8">0000000000000000</boss_id>
  <os_version type="hexBinary" length="8">000500101000400A</os_version>
  <app_size type="hexBinary" length="8">0000000000000000</app_size>
  <common_save_size type="hexBinary" length="8">0000000000000000</common_save_size>
  <account_save_size type="hexBinary" length="8">0000000000000000</account_save_size>
  <common_boss_size type="hexBinary" length="8">0000000000000000</common_boss_size>
  <account_boss_size type="hexBinary" length="8">0000000000000000</account_boss_size>
  <save_no_rollback type="unsignedInt" length="4">0</save_no_rollback>
  <join_game_id type="hexBinary" length="4">00000000</join_game_id>
  <join_game_mode_mask type="hexBinary" length="8">0000000000000000</join_game_mode_mask>
  <bg_daemon_enable type="unsignedInt" length="4">1</bg_daemon_enable>
  <olv_accesskey type="unsignedInt" length="4">0</olv_accesskey>
  <wood_tin type="unsignedInt" length="4">0</wood_tin>
  <e_manual type="unsignedInt" length="4">0</e_manual>
  <e_manual_version type="unsignedInt" length="4">0</e_manual_version>
  <region type="hexBinary" length="4">FFFFFFFF</region>
  <pc_cero type="unsignedInt" length="4">128</pc_cero>
  <pc_esrb type="unsignedInt" length="4">128</pc_esrb>
  <pc_bbfc type="unsignedInt" length="4">192</pc_bbfc>
  <pc_usk type="unsignedInt" length="4">128</pc_usk>
  <pc_pegi_gen type="unsignedInt" length="4">128</pc_pegi_gen>
  <pc_pegi_fin type="unsignedInt" length="4">192</pc_pegi_fin>
  <pc_pegi_prt type="unsignedInt" length="4">128</pc_pegi_prt>
  <pc_pegi_bbfc type="unsignedInt" length="4">128</pc_pegi_bbfc>
  <pc_cob type="unsignedInt" length="4">128</pc_cob>
  <pc_grb type="unsignedInt" length="4">128</pc_grb>
  <pc_cgsrr type="unsignedInt" length="4">128</pc_cgsrr>
  <pc_oflc type="unsignedInt" length="4">128</pc_oflc>
  <pc_reserved0 type="unsignedInt" length="4">192</pc_reserved0>
  <pc_reserved1 type="unsignedInt" length="4">192</pc_reserved1>
  <pc_reserved2 type="unsignedInt" length="4">192</pc_reserved2>
  <pc_reserved3 type="unsignedInt" length="4">192</pc_reserved3>
  <ext_dev_nunchaku type="unsignedInt" length="4">1</ext_dev_nunchaku>
  <ext_dev_classic type="unsignedInt" length="4">0</ext_dev_classic>
  <ext_dev_urcc type="unsignedInt" length="4">1</ext_dev_urcc>
  <ext_dev_board type="unsignedInt" length="4">0</ext_dev_board>
  <ext_dev_usb_keyboard type="unsignedInt" length="4">1</ext_dev_usb_keyboard>
  <ext_dev_etc type="unsignedInt" length="4">0</ext_dev_etc>
  <ext_dev_etc_name type="string" length="512"></ext_dev_etc_name>
  <eula_version type="unsignedInt" length="4">0</eula_version>
  <drc_use type="unsignedInt" length="4">1</drc_use>
  <network_use type="unsignedInt" length="4">1</network_use>
  <online_account_use type="unsignedInt" length="4">0</online_account_use>
  <direct_boot type="unsignedInt" length="4">0</direct_boot>
  <reserved_flag0 type="hexBinary" length="4">00010001</reserved_flag0>
  <reserved_flag1 type="hexBinary" length="4">00000000</reserved_flag1>
  <reserved_flag2 type="hexBinary" length="4">00000000</reserved_flag2>
  <reserved_flag3 type="hexBinary" length="4">00000000</reserved_flag3>
  <reserved_flag4 type="hexBinary" length="4">00000000</reserved_flag4>
  <reserved_flag5 type="hexBinary" length="4">00000000</reserved_flag5>
  <reserved_flag6 type="hexBinary" length="4">00000003</reserved_flag6>
  <reserved_flag7 type="hexBinary" length="4">00000000</reserved_flag7>
{lang_xml}
{addon_xml}
</menu>
""", encoding="utf-8", newline="\n")

        boot_dir = args.boot_assets or (Path(__file__).resolve().parents[1] / "wiiu" / "assets" / "boot")
        write_uncompressed_tga(boot_dir / "iconTex.png", in_dir / "meta" / "iconTex.tga", (128, 128), 32)
        write_uncompressed_tga(boot_dir / "bootTvTex.png", in_dir / "meta" / "bootTvTex.tga", (1280, 720), 24)
        write_uncompressed_tga(boot_dir / "bootDrcTex.png", in_dir / "meta" / "bootDrcTex.tga", (854, 480), 24)
        write_uncompressed_tga(boot_dir / "iconTex.png", in_dir / "meta" / "bootLogoTex.tga", (170, 42), 32)
        for movie_candidate in (boot_dir / "bootMovie.h264", args.tools_dir / "bootMovie.h264"):
            if movie_candidate.is_file():
                shutil.copy2(movie_candidate, in_dir / "meta" / "bootMovie.h264")
                break
        else:
            raise SystemExit(f"bootMovie.h264 not found in {boot_dir} or {args.tools_dir}")
        for sound_candidate in (boot_dir / "bootSound.btsnd", args.tools_dir / "bootSound.btsnd"):
            if sound_candidate.is_file():
                shutil.copy2(sound_candidate, in_dir / "meta" / "bootSound.btsnd")
                break
        else:
            raise SystemExit(f"bootSound.btsnd not found in {boot_dir} or {args.tools_dir}")

        # Prefer portable Java 8 JRE if present in tools_dir/jre8/ (NUSPacker 0.3-i targets Java 8).
        java_bin = "java"
        jre8_candidates = list((args.tools_dir / "jre8").glob("*/bin/java.exe")) + list(
            (args.tools_dir / "jre8").glob("*/bin/java")
        )
        if jre8_candidates:
            java_bin = str(jre8_candidates[0])

        # Invoke NUSPacker strictly without -encryptKeyWith so it reads its local file directly.
        # Capture and drop any output lines referencing keys so key material never reaches logs.
        proc = subprocess.run(
            [java_bin, "-jar", "NUSPacker.jar", "-in", str(in_dir), "-out", str(out_dir)],
            cwd=str(args.tools_dir),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        if proc.returncode != 0:
            safe_lines = [ln for ln in proc.stdout.splitlines() if "key" not in ln.lower()]
            raise SystemExit(
                f"NUSPacker failed (rc={proc.returncode}):\n" + "\n".join(safe_lines[-30:])
            )

        args.out_zip.parent.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(args.out_zip, "w", compression=zipfile.ZIP_STORED) as zf:
            for item in sorted(out_dir.iterdir()):
                if item.is_file():
                    zf.write(item, arcname=item.name)

    zip_sha = sha256_file(args.out_zip)
    zip_size = args.out_zip.stat().st_size
    summary = {
        "version": args.version,
        "title_id": tid_hex,
        "product_code": prod_code,
        "install_format": "wup",
        "max_codesize_hex": f"0x{max_codesize_hex}",
        "max_codesize_bytes": max_codesize,
        "wup_zip_name": args.out_zip.name,
        "wup_zip_size_bytes": zip_size,
        "wup_zip_sha256": zip_sha,
        **metrics,
    }
    if args.meta_json:
        args.meta_json.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(summary, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
