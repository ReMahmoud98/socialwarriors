#!/usr/bin/env python3
"""Safely extract raster bitmaps embedded in SWF files without executing scripts.

JPEG tags are preserved as JPEG payloads. Lossless bitmap tags are converted to
PNG using only the Python standard library. JPEG3/JPEG4 alpha planes are kept
as separate, validated grayscale PNG files because compositing requires a JPEG
decoder, which is intentionally not a dependency of this tool.
"""
from __future__ import annotations

import argparse
import hashlib
import json
import lzma
import struct
import os
import shutil
import tempfile
import zlib
from pathlib import Path
from typing import Any

MAX_SWF_BYTES = 128 * 1024 * 1024
MAX_DECODED_SWF_BYTES = 256 * 1024 * 1024
MAX_TAG_BYTES = 64 * 1024 * 1024
MAX_PIXELS = 16_000_000
MAX_BITMAP_BYTES = 96 * 1024 * 1024
MAX_OUTPUT_BYTES = 256 * 1024 * 1024
MAX_TAGS = 1_000_000
MAX_DEPTH = 32


class ExtractError(ValueError):
    pass


def _atomic_write_text(path: Path, content: str) -> None:
    """Replace a UTF-8 text file only after a complete, synced sibling write."""
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.is_symlink():
        raise ExtractError("output text path must not be a symlink")
    if path.exists() and not path.is_file():
        raise ExtractError("output text path must be a regular file")
    fd, temporary = tempfile.mkstemp(prefix=f".{path.name}.staging-", dir=path.parent)
    temp_path = Path(temporary)
    try:
        with os.fdopen(fd, "w", encoding="utf-8", newline="\n") as stream:
            stream.write(content)
            stream.flush()
            os.fsync(stream.fileno())
        if path.is_symlink():
            raise ExtractError("output text path became a symlink during write")
        os.replace(temp_path, path)
        try:
            directory = os.open(path.parent, os.O_RDONLY)
            try:
                os.fsync(directory)
            finally:
                os.close(directory)
        except OSError:
            pass
    finally:
        if temp_path.exists():
            temp_path.unlink()


class _OutputBudget:
    def __init__(self, limit: int):
        if limit < 0:
            raise ExtractError("bitmap output limit must not be negative")
        self.limit = limit
        self.used = 0

    def write_bytes(self, path: Path, data: bytes) -> None:
        if len(data) > self.limit - self.used:
            raise ExtractError("bitmap extraction output size limit exceeded")
        path.write_bytes(data)
        self.used += len(data)


def _bounded_zlib(data: bytes, expected: int, limit: int) -> bytes:
    if expected < 0 or expected > limit:
        raise ExtractError("declared decompressed bitmap size exceeds safety limit")
    dec = zlib.decompressobj()
    try:
        out = dec.decompress(data, expected + 1)
        if len(out) > expected or dec.unconsumed_tail:
            raise ExtractError("zlib output exceeds declared bitmap size")
        out += dec.flush()
    except zlib.error as exc:
        raise ExtractError(f"invalid zlib bitmap stream: {exc}") from exc
    if len(out) != expected or not dec.eof or dec.unused_data:
        raise ExtractError("zlib bitmap stream length or termination is invalid")
    return out



def _read_swf_file(path: Path, limit: int = MAX_SWF_BYTES) -> bytes:
    """Read at most limit + 1 bytes so oversized files are rejected before loading."""
    if limit < 0:
        raise ValueError("input size limit must not be negative")
    with path.open("rb") as stream:
        raw = stream.read(limit + 1)
    if len(raw) > limit:
        raise ExtractError("SWF file exceeds input size limit")
    return raw


def _swf_body(raw: bytes) -> tuple[bytes, str, int]:
    if len(raw) > MAX_SWF_BYTES:
        raise ExtractError("SWF file exceeds input size limit")
    if len(raw) < 8:
        raise ExtractError("truncated SWF header")
    sig, version = raw[:3], raw[3]
    declared = struct.unpack_from("<I", raw, 4)[0]
    if declared < 8 or declared > MAX_DECODED_SWF_BYTES:
        raise ExtractError("declared SWF size exceeds safety limit")
    expected = declared - 8
    if sig == b"FWS":
        body, compression = raw[8:], "none"
    elif sig == b"CWS":
        dec = zlib.decompressobj()
        try:
            body = dec.decompress(raw[8:], expected + 1)
            if len(body) > expected or dec.unconsumed_tail:
                raise ExtractError("SWF decompression exceeds declared size")
            body += dec.flush()
        except zlib.error as exc:
            raise ExtractError(f"invalid CWS stream: {exc}") from exc
        if not dec.eof or dec.unused_data:
            raise ExtractError("invalid CWS stream termination")
        compression = "zlib"
    elif sig == b"ZWS":
        if len(raw) < 17:
            raise ExtractError("truncated ZWS LZMA header")
        compressed_length = struct.unpack_from("<I", raw, 8)[0]
        if compressed_length > MAX_SWF_BYTES or len(raw) != 17 + compressed_length:
            raise ExtractError("ZWS compressed length is invalid")
        prop = raw[12]
        if prop >= 9 * 5 * 5:
            raise ExtractError("invalid ZWS LZMA properties")
        lc = prop % 9
        remainder = prop // 9
        lp = remainder % 5
        pb = remainder // 5
        dictionary_size = struct.unpack_from("<I", raw, 13)[0]
        if dictionary_size < 4096 or dictionary_size > MAX_DECODED_SWF_BYTES:
            raise ExtractError("ZWS LZMA dictionary exceeds safety limit")
        dec = lzma.LZMADecompressor(
            format=lzma.FORMAT_RAW,
            filters=[{"id": lzma.FILTER_LZMA1, "dict_size": dictionary_size,
                      "lc": lc, "lp": lp, "pb": pb}],
        )
        try:
            body = dec.decompress(raw[17:], max_length=expected + 1)
        except lzma.LZMAError as exc:
            raise ExtractError(f"invalid ZWS LZMA stream: {exc}") from exc
        if len(body) > expected or not dec.eof or dec.unused_data:
            raise ExtractError("ZWS decompression exceeds declared size or has invalid termination")
        compression = "lzma"
    else:
        raise ExtractError("unknown SWF signature")
    if len(body) != expected:
        raise ExtractError("SWF declared length does not match decoded body")
    return body, compression, version


def _rect_bytes(body: bytes) -> int:
    if not body:
        raise ExtractError("missing SWF frame RECT")
    bits = body[0] >> 3
    size = (5 + bits * 4 + 7) // 8
    if size > len(body):
        raise ExtractError("truncated SWF frame RECT")
    return size


def _tags(body: bytes, start: int):
    count = 0

    def walk(offset: int, end: int, depth: int):
        nonlocal count
        if depth > MAX_DEPTH:
            raise ExtractError("nested sprite depth limit exceeded")
        terminated = False
        while offset < end:
            if end - offset < 2:
                raise ExtractError("truncated tag header")
            head = struct.unpack_from("<H", body, offset)[0]
            offset += 2
            code, length = head >> 6, head & 63
            if length == 63:
                if end - offset < 4:
                    raise ExtractError("truncated long tag length")
                length = struct.unpack_from("<I", body, offset)[0]
                offset += 4
            if length > MAX_TAG_BYTES or offset + length > end:
                raise ExtractError("tag length exceeds limit or containing stream")
            count += 1
            if count > MAX_TAGS:
                raise ExtractError("SWF tag count limit exceeded")
            payload = body[offset:offset + length]
            if code == 0 and length != 0:
                raise ExtractError("SWF End tag must not contain a payload")
            yield code, payload, depth
            if code == 39:
                if length < 4:
                    raise ExtractError("truncated DefineSprite header")
                yield from walk(offset + 4, offset + length, depth + 1)
            offset += length
            if code == 0:
                if offset != end:
                    raise ExtractError("SWF tag stream contains bytes after its End tag")
                terminated = True
                break
        if not terminated:
            raise ExtractError("SWF tag stream is missing its End tag")
    yield from walk(start, len(body), 0)


def _png_chunk(kind: bytes, data: bytes) -> bytes:
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xffffffff)


def _write_png(path: Path, width: int, height: int, rgba: bytes,
               budget: _OutputBudget) -> None:
    if width <= 0 or height <= 0 or width * height > MAX_PIXELS:
        raise ExtractError("bitmap dimensions exceed safety limits")
    if len(rgba) != width * height * 4 or len(rgba) > MAX_BITMAP_BYTES:
        raise ExtractError("decoded RGBA buffer has an invalid size")
    scanlines = b"".join(b"\x00" + rgba[y * width * 4:(y + 1) * width * 4] for y in range(height))
    encoded = (b"\x89PNG\r\n\x1a\n"
               + _png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0))
               + _png_chunk(b"IDAT", zlib.compress(scanlines, 6))
               + _png_chunk(b"IEND", b""))
    budget.write_bytes(path, encoded)


def _lossless_png(payload: bytes, tag_code: int) -> tuple[int, int, int, bytes]:
    if len(payload) < 7:
        raise ExtractError("truncated DefineBitsLossless tag")
    char_id, fmt, width, height = struct.unpack_from("<HBHH", payload, 0)
    if width == 0 or height == 0 or width * height > MAX_PIXELS:
        raise ExtractError("lossless bitmap dimensions exceed safety limits")
    alpha = tag_code == 36
    pos = 7
    if fmt == 3:
        if pos >= len(payload):
            raise ExtractError("missing lossless color table size")
        palette_count = payload[pos] + 1
        pos += 1
        entry_size = 4 if alpha else 3
        palette_bytes = palette_count * entry_size
        row_bytes = (width + 3) & ~3
        expected = palette_bytes + row_bytes * height
        packed = _bounded_zlib(payload[pos:], expected, MAX_BITMAP_BYTES)
        palette_raw = packed[:palette_bytes]
        indices = packed[palette_bytes:]
        palette = []
        for i in range(palette_count):
            item = palette_raw[i * entry_size:(i + 1) * entry_size]
            if alpha:
                a, r, g, b = item
                if a:
                    r, g, b = (min(255, channel * 255 // a) for channel in (r, g, b))
                else:
                    r = g = b = 0
            else:
                r, g, b = item
                a = 255
            palette.append((r, g, b, a))
        pixels = bytearray(width * height * 4)
        for y in range(height):
            for x in range(width):
                idx = indices[y * row_bytes + x]
                if idx >= palette_count:
                    raise ExtractError("lossless bitmap references missing palette entry")
                pixels[(y * width + x) * 4:(y * width + x + 1) * 4] = bytes(palette[idx])
        return char_id, width, height, bytes(pixels)
    if fmt == 4:
        if alpha:
            raise ExtractError("15-bit lossless alpha format is not valid")
        row_bytes = ((width * 2 + 3) // 4) * 4
        packed = _bounded_zlib(payload[pos:], row_bytes * height, MAX_BITMAP_BYTES)
        pixels = bytearray(width * height * 4)
        for y in range(height):
            for x in range(width):
                value = struct.unpack_from("<H", packed, y * row_bytes + x * 2)[0]
                r = ((value >> 10) & 31) * 255 // 31
                g = ((value >> 5) & 31) * 255 // 31
                b = (value & 31) * 255 // 31
                pixels[(y * width + x) * 4:(y * width + x + 1) * 4] = bytes((r, g, b, 255))
        return char_id, width, height, bytes(pixels)
    if fmt == 5:
        packed = _bounded_zlib(payload[pos:], width * height * 4, MAX_BITMAP_BYTES)
        pixels = bytearray(width * height * 4)
        for i in range(width * height):
            a, r, g, b = packed[i * 4:i * 4 + 4]
            if not alpha:
                a = 255
            elif a:
                r, g, b = (min(255, channel * 255 // a) for channel in (r, g, b))
            else:
                r = g = b = 0
            pixels[i * 4:i * 4 + 4] = bytes((r, g, b, a))
        return char_id, width, height, bytes(pixels)
    raise ExtractError(f"unsupported lossless bitmap format {fmt}")


def _jpeg_dimensions(data: bytes) -> tuple[int, int]:
    if len(data) < 4 or data[:2] != b"\xff\xd8":
        raise ExtractError("invalid JPEG start marker")
    pos = 2
    sof = {0xC0, 0xC1, 0xC2, 0xC3, 0xC5, 0xC6, 0xC7, 0xC9, 0xCA, 0xCB, 0xCD, 0xCE, 0xCF}
    while pos + 4 <= len(data):
        if data[pos] != 0xFF:
            pos += 1
            continue
        while pos < len(data) and data[pos] == 0xFF:
            pos += 1
        if pos >= len(data):
            break
        marker = data[pos]
        pos += 1
        if marker in {0xD8, 0xD9} or 0xD0 <= marker <= 0xD7 or marker == 0x01:
            continue
        if pos + 2 > len(data):
            break
        seglen = struct.unpack_from(">H", data, pos)[0]
        if seglen < 2 or pos + seglen > len(data):
            raise ExtractError("invalid JPEG segment length")
        if marker in sof:
            if seglen < 7:
                raise ExtractError("truncated JPEG frame header")
            height, width = struct.unpack_from(">HH", data, pos + 3)
            if width == 0 or height == 0 or width * height > MAX_PIXELS:
                raise ExtractError("JPEG dimensions exceed safety limits")
            return width, height
        pos += seglen
        if marker == 0xDA:
            break
    raise ExtractError("JPEG dimensions could not be determined")


def _merge_jpeg_tables(tables: bytes, image_data: bytes) -> bytes:
    """Rebuild a legacy DefineBits JPEG using its file-level JPEGTables record."""
    if len(tables) + len(image_data) > MAX_BITMAP_BYTES:
        raise ExtractError("legacy JPEG table/image data exceeds the bitmap size limit")
    if not tables.startswith(b"\xff\xd8"):
        raise ExtractError("JPEGTables is missing its JPEG SOI marker")
    if not image_data:
        raise ExtractError("DefineBits JPEG image data is empty")

    table_body = tables[2:]
    if table_body.endswith(b"\xff\xd9"):
        table_body = table_body[:-2]
    image_body = image_data[2:] if image_data.startswith(b"\xff\xd8") else image_data
    if image_body.endswith(b"\xff\xd9"):
        image_body = image_body[:-2]
    jpeg = b"\xff\xd8" + table_body + image_body + b"\xff\xd9"
    if len(jpeg) > MAX_BITMAP_BYTES:
        raise ExtractError("reconstructed legacy JPEG exceeds the bitmap size limit")
    _jpeg_dimensions(jpeg)
    return jpeg


def _jpeg_tag(payload: bytes, code: int, jpeg_tables: bytes | None = None) -> tuple[int, bytes, bytes | None]:
    if len(payload) < 2:
        raise ExtractError("truncated JPEG bitmap tag")
    char_id = struct.unpack_from("<H", payload, 0)[0]
    if code == 6:
        jpeg_data = payload[2:]
        try:
            _jpeg_dimensions(jpeg_data)
            jpeg = jpeg_data
            if not jpeg.endswith(b"\xff\xd9"):
                jpeg += b"\xff\xd9"
        except ExtractError:
            if jpeg_tables is None:
                raise ExtractError("DefineBits requires a valid JPEG stream or a preceding JPEGTables tag")
            jpeg = _merge_jpeg_tables(jpeg_tables, jpeg_data)
        alpha = None
    elif code == 21:
        jpeg = payload[2:]
        alpha = None
    else:
        if len(payload) < (6 if code == 35 else 8):
            raise ExtractError("truncated JPEG-with-alpha tag")
        alpha_offset = struct.unpack_from("<I", payload, 2)[0]
        data_start = 6
        if code == 90:
            data_start += 2  # reserved/deblocking parameter
        if alpha_offset > len(payload) - data_start:
            raise ExtractError("JPEG alpha offset exceeds tag payload")
        jpeg = payload[data_start:data_start + alpha_offset]
        alpha = payload[data_start + alpha_offset:]
        if not jpeg or not alpha:
            raise ExtractError("JPEG or alpha payload is empty")
    if not jpeg:
        raise ExtractError("JPEG payload is empty")
    _jpeg_dimensions(jpeg)
    return char_id, jpeg, alpha


def _alpha_png(path: Path, compressed: bytes, width: int, height: int,
               budget: _OutputBudget) -> None:
    raw = _bounded_zlib(compressed, width * height, MAX_BITMAP_BYTES)
    rows = b"".join(b"\x00" + raw[y * width:(y + 1) * width] for y in range(height))
    data = (b"\x89PNG\r\n\x1a\n"
            + _png_chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0))
            + _png_chunk(b"IDAT", zlib.compress(rows, 6))
            + _png_chunk(b"IEND", b""))
    budget.write_bytes(path, data)


def extract_bytes(raw: bytes, output: Path, source_name: str = "input.swf",
                  max_output_bytes: int = MAX_OUTPUT_BYTES) -> dict[str, Any]:
    budget = _OutputBudget(max_output_bytes)
    body, compression, version = _swf_body(raw)
    rect = _rect_bytes(body)
    if len(body) < rect + 4:
        raise ExtractError("truncated SWF frame header")
    output.mkdir(parents=True, exist_ok=True)
    records: list[dict[str, Any]] = []
    unsupported_bitmaps: list[dict[str, Any]] = []
    seen_character_ids: set[int] = set()
    jpeg_tables: bytes | None = None
    for code, payload, depth in _tags(body, rect + 4):
        if code == 8:  # JPEGTables is shared by legacy DefineBits (tag 6).
            jpeg_tables = payload
            continue
        if code not in {6, 20, 21, 35, 36, 90}:
            continue
        if code in {20, 36}:
            char_id, width, height, rgba = _lossless_png(payload, code)
            if char_id in seen_character_ids:
                raise ExtractError(f"duplicate SWF bitmap character ID {char_id}")
            seen_character_ids.add(char_id)
            name = f"character_{char_id:05d}.png"
            _write_png(output / name, width, height, rgba, budget)
            record = {"character_id": char_id, "format": "png", "path": name,
                      "width": width, "height": height, "alpha": code == 36}
        else:
            if len(payload) < 2:
                raise ExtractError("truncated JPEG bitmap tag")
            char_id = struct.unpack_from("<H", payload, 0)[0]
            if char_id in seen_character_ids:
                raise ExtractError(f"duplicate SWF bitmap character ID {char_id}")
            # Reserve the ID even when this legacy bitmap cannot be reconstructed,
            # so a later duplicate definition cannot silently shadow the bad record.
            seen_character_ids.add(char_id)
            try:
                char_id, jpeg, alpha = _jpeg_tag(payload, code, jpeg_tables)
            except ExtractError as exc:
                if code != 6:
                    raise
                unsupported_bitmaps.append({
                    "character_id": char_id,
                    "tag_code": code,
                    "tag_depth": depth,
                    "reason": str(exc),
                })
                continue
            name = f"character_{char_id:05d}.jpg"
            budget.write_bytes(output / name, jpeg)
            width, height = _jpeg_dimensions(jpeg)
            record = {"character_id": char_id, "format": "jpeg", "path": name,
                      "width": width, "height": height, "alpha": alpha is not None}
            if alpha is not None:
                alpha_name = f"character_{char_id:05d}_alpha.png"
                _alpha_png(output / alpha_name, alpha, width, height, budget)
                record["alpha_payload"] = alpha_name
                record["alpha_encoding"] = "grayscale-png"
        record.update({"tag_code": code, "tag_depth": depth,
                       "source": source_name,
                       "source_sha256": hashlib.sha256(raw).hexdigest()})
        records.append(record)
    manifest = {"schema_version": 1, "source": source_name,
                "source_sha256": hashlib.sha256(raw).hexdigest(),
                "swf_version": version, "compression": compression,
                "bitmap_count": len(records), "bitmaps": records,
                "unsupported_bitmaps": unsupported_bitmaps}
    manifest_bytes = (json.dumps(manifest, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    budget.write_bytes(output / "manifest.json", manifest_bytes)
    return manifest


def _publish_directory(staging: Path, destination: Path) -> None:
    if destination.is_symlink() or (destination.exists() and not destination.is_dir()):
        raise ExtractError("bitmap output must be a real directory, not a symlink or file")
    backup = None
    if destination.exists():
        backup = Path(tempfile.mkdtemp(prefix=f".{destination.name}.backup-", dir=destination.parent))
        backup.rmdir()
        os.replace(destination, backup)
    try:
        os.replace(staging, destination)
    except Exception:
        if backup is not None:
            os.replace(backup, destination)
        raise
    if backup is not None:
        shutil.rmtree(backup, ignore_errors=True)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("swf", type=Path)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    output = args.output.absolute()
    try:
        source = args.swf.resolve()
        destination = output.resolve()
        if destination == source or destination in source.parents or source in destination.parents:
            raise ExtractError("SWF input and bitmap output paths must not overlap")
        raw = _read_swf_file(args.swf)
        output.parent.mkdir(parents=True, exist_ok=True)
        staging = Path(tempfile.mkdtemp(prefix=f".{output.name}.staging-", dir=output.parent))
        try:
            result = extract_bytes(raw, staging, args.swf.name)
            _publish_directory(staging, output)
        finally:
            if staging.exists():
                shutil.rmtree(staging, ignore_errors=True)
    except (OSError, ExtractError) as exc:
        parser.error(str(exc))
    print(f"Extracted {result['bitmap_count']} bitmap tags to {output}")
    print(f"Manifest: {output / 'manifest.json'}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
