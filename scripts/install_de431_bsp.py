#!/usr/bin/env python3
"""从 NASA NAIF 官方公有领域 DE431（de431_part-2.bsp）按 HTTP Range 裁剪出标准 SPK 文件。

无需下载完整 1.87 GB 文件，仅通过 HTTP Range 拉取指定年份窗口（默认 1800–2200 年）内
印度占星所需的 8 个天体切比雪夫段（约 29.4 MB），组装为标准 NAIF DAF/SPK Type 2 文件。
也可成对指定 --birth-start-year 与 --birth-end-year，为出生前后的大运预留星历。
地球相对地月质心（NAIF 399）可由 DE431 精确地月质量比 EMRAT 反算，无需重复存储。

数据版权：NASA / JPL DE431 为美国政府公有领域（Public Domain）数据，可免费商用。
"""

from __future__ import annotations

import argparse
import hashlib
import logging
import math
import os
import re
import struct
import tempfile
import urllib.error
import urllib.request
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

logger = logging.getLogger("install_de431_bsp")

RUST_ROOT = Path(__file__).resolve().parents[1]
DEFAULT_TARGET = RUST_ROOT / "data" / "de431_1800_2200.bsp"
DEFAULT_1800_2200_SHA256 = "e42488a7b554fa3c46d0c5f40847b4be796c459b60851a8b476cff70c17b2c80"
BIRTH_1900_2100_SHA256 = "1c48ee5b03d99f677ce0e6f0654e894456afe50bce5f610bf06e3e02fad3c4d3"
DE431_PART2_URL = (
    "https://naif.jpl.nasa.gov/pub/naif/generic_kernels/spk/planets/de431_part-2.bsp"
)
# 印度占星必需的 8 个 NAIF 天体段（剔除可精确反算的冗余地球段 399）
VEDIC_TARGETS: tuple[tuple[int, str], ...] = (
    (301, "DE431 MOON WRT EMB"),
    (10, "DE431 SUN WRT SSB"),
    (3, "DE431 EMB WRT SSB"),
    (1, "DE431 MERCURY BARY WRT SSB"),
    (2, "DE431 VENUS BARY WRT SSB"),
    (4, "DE431 MARS BARY WRT SSB"),
    (5, "DE431 JUPITER BARY WRT SSB"),
    (6, "DE431 SATURN BARY WRT SSB"),
)
SECONDS_PER_DAY = 86400.0
J2000_JD = 2451545.0
CHUNK_SIZE = 4 * 1024 * 1024  # 每次 HTTP Range 最多 4 MB，避免单请求超时


class De431InstallError(RuntimeError):
    """DE431 裁剪、下载或校验失败。"""


def _year_to_et_seconds(year: float) -> float:
    jd = J2000_JD + (year - 2000.0) * 365.25
    return (jd - J2000_JD) * SECONDS_PER_DAY


def _fetch_range(url: str, start: int, end: int) -> bytes:
    """使用 HTTP Range 获取闭区间 [start, end] 字节，大区间自动分块拉取。"""
    out = bytearray()
    pos = start
    while pos <= end:
        chunk_end = min(pos + CHUNK_SIZE - 1, end)
        req = urllib.request.Request(
            url,
            headers={
                "User-Agent": "jhora-de431-slicer/1.0",
                "Range": f"bytes={pos}-{chunk_end}",
            },
        )
        try:
            with urllib.request.urlopen(req, timeout=120) as resp:
                content_range = resp.headers.get("Content-Range", "")
                if resp.status != 206 or not content_range.startswith(f"bytes {pos}-{chunk_end}/"):
                    raise De431InstallError(
                        f"服务器未返回请求的字节区间 {pos}-{chunk_end}，"
                        f"HTTP {resp.status}，Content-Range={content_range!r}"
                    )
                chunk = resp.read(chunk_end - pos + 2)
        except (OSError, urllib.error.URLError) as exc:
            raise De431InstallError(f"拉取字节区间 {pos}-{chunk_end} 失败: {exc}") from exc
        expected = chunk_end - pos + 1
        if len(chunk) != expected:
            raise De431InstallError(
                f"字节长度不符: got {len(chunk)}, expected {expected} (range {pos}-{chunk_end})"
            )
        out.extend(chunk)
        pos = chunk_end + 1
    return bytes(out)


def _read_local_range(path: Path, start: int, end: int) -> bytes:
    with path.open("rb") as f:
        f.seek(start)
        data = f.read(end - start + 1)
    if len(data) != end - start + 1:
        raise De431InstallError(f"本地文件读取截断: {path}")
    return data


def _sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


@dataclass(frozen=True)
class _Segment:
    center: int
    start_addr: int
    init: float
    intlen: float
    rsize: int
    nrec: int


def _window(start: int, end: int, births: bool, tid: int) -> tuple[float, float]:
    if not (2 <= start <= end <= 17000) or (start == end and not births):
        raise De431InstallError(f"年份范围无效: {start}..{end}")
    if births and tid in (301, 3, 10):
        # 月宿大运最多回溯 21 年。十二个主期每期至多 13 年，含末出生年。
        start -= 21
        end += 12 * 13 + 1
    if start < 2 or end > 17000:
        raise De431InstallError(f"大运需要的星历年份超出范围: {start}..{end}")
    return _year_to_et_seconds(start - 1), _year_to_et_seconds(end + 1)


def _read_segments(
    reader: Callable[[int, int], bytes],
    start: int,
    end: int,
    births: bool,
) -> dict[int, _Segment]:
    hdr = reader(0, 1023)
    if struct.unpack_from("<8sii", hdr) != (b"DAF/SPK ", 2, 6) or hdr[88:96] != b"LTL-IEEE":
        raise De431InstallError("文件不是受支持的 DAF/SPK 小端星历")
    rec, _, free = struct.unpack_from("<iii", hdr, 76)
    wanted = dict(VEDIC_TARGETS)
    segments = {}
    seen = set()
    while rec:
        if rec < 2 or rec in seen or rec * 128 >= free:
            raise De431InstallError(f"无效或重复的 SPK 摘要记录 {rec}")
        seen.add(rec)
        offset = (rec - 1) * 1024
        data = reader(offset, offset + 2047)
        nxt, _, count = struct.unpack_from("<ddd", data)
        if not (nxt.is_integer() and count.is_integer() and 0 <= count <= 25):
            raise De431InstallError("无效的 SPK 摘要计数")
        for index in range(int(count)):
            t0, t1, tid, center, frame, kind, first, last = struct.unpack_from(
                "<dd6i", data, 24 + 40 * index
            )
            if tid not in wanted:
                continue
            name = data[1024 + 40 * index : 1064 + 40 * index].strip()
            if not re.match(rb"DE-?0*431(?![0-9])", name):
                raise De431InstallError(f"天体段 {tid} 无法确认 DE431 版本: {name!r}")
            if (
                tid in segments
                or kind != 2
                or frame != 1
                or center != (3 if tid == 301 else 0)
                or not (1 <= first < last - 3 and last < free)
            ):
                raise De431InstallError(f"天体段 {tid} 的类型、参考系或地址无效")
            init, length, size, records = struct.unpack("<4d", reader((last - 4) * 8, last * 8 - 1))
            if not (
                size.is_integer()
                and 5 <= size <= 98
                and (size - 2) % 3 == 0
                and records.is_integer()
                and records > 0
                and math.isfinite(length)
                and length > 0
                and size * records == last - first - 3
                and math.isfinite(init)
                and init <= t0 < t1 <= init + length * records
            ):
                raise De431InstallError(f"天体段 {tid} 的记录长度或时间范围无效")
            required_start, required_end = _window(start, end, births, tid)
            if t0 > required_start or t1 < required_end:
                actual = [2000 + t / (365.25 * SECONDS_PER_DAY) for t in (t0, t1)]
                needed = [
                    2000 + t / (365.25 * SECONDS_PER_DAY) for t in (required_start, required_end)
                ]
                raise De431InstallError(
                    f"天体段 {tid} 覆盖不足，实际 {actual[0]:.2f}–{actual[1]:.2f}，"
                    f"需要 {needed[0]:.0f}–{needed[1]:.0f}"
                )
            segments[tid] = _Segment(center, first, init, length, int(size), int(records))
        rec = int(nxt)
    missing = wanted.keys() - segments.keys()
    if missing:
        raise De431InstallError(f"文件缺少必需天体段: {sorted(missing)}")
    return segments


def verify_slice(
    path: Path,
    start: int,
    end: int,
    *,
    births: bool = False,
    sha256: str | None = None,
) -> str:
    """所有窗口检查格式、版本、记录及覆盖范围。默认切片始终使用锁定摘要。"""
    segments = _read_segments(lambda a, b: _read_local_range(path, a, b), start, end, births)
    if path.stat().st_size % 1024:
        raise De431InstallError("SPK 文件未按 1024 字节对齐，可能已截断")
    with path.open("rb") as f:
        for tid, seg in segments.items():
            f.seek((seg.start_addr - 1) * 8)
            for i in range(seg.nrec):
                block = f.read(seg.rsize * 8)
                if len(block) != seg.rsize * 8:
                    raise De431InstallError(f"天体段 {tid} 缺少记录 {i}")
                mid, radius = struct.unpack_from("<dd", block)
                if (
                    mid != seg.init + (i + 0.5) * seg.intlen
                    or radius != seg.intlen / 2
                    or not all(math.isfinite(v) for v in struct.unpack(f"<{seg.rsize}d", block))
                ):
                    raise De431InstallError(f"天体段 {tid} 的记录 {i} 无效")
    digest = _sha256_file(path)
    locked = {
        (False, 1800, 2200): DEFAULT_1800_2200_SHA256,
        (True, 1900, 2100): BIRTH_1900_2100_SHA256,
    }.get((births, start, end))
    for expected in (locked, sha256):
        if expected is not None and digest != expected.lower():
            raise De431InstallError(f"SHA-256 不匹配: got {digest}, expected {expected}")
    if locked or sha256:
        logger.info("结构、覆盖范围与 SHA-256 校验通过: %s", digest)
    else:
        logger.info("结构与覆盖范围校验通过，SHA-256 仅计算、未比对: %s", digest)
    return digest


def build_de431_slice(
    target_path: Path,
    *,
    start_year: int = 1800,
    end_year: int = 2200,
    local_source: Path | None = None,
    births: bool = False,
    sha256: str | None = None,
) -> tuple[int, str]:
    """按星历窗口或出生年份范围裁剪。仅在临时文件核验成功后替换目标。"""
    _window(start_year, end_year, births, 301)
    target_path = target_path.expanduser().resolve()
    if local_source is not None and local_source.resolve() == target_path:
        raise De431InstallError("源文件与目标文件不能相同")
    if target_path == DEFAULT_TARGET.resolve() and (
        births or (start_year, end_year) != (1800, 2200)
    ):
        raise De431InstallError("自定义窗口不能替换默认锁定星历，请另选 --target")
    reader = (
        (lambda s, e: _read_local_range(local_source, s, e))
        if local_source is not None
        else (lambda s, e: _fetch_range(DE431_PART2_URL, s, e))
    )
    src_segments = _read_segments(reader, start_year, end_year, births)

    target_path.parent.mkdir(parents=True, exist_ok=True)

    summaries: list[tuple[float, float, int, int, int, int, int, int, str]] = []
    # Record 1 = File Record, Record 2 = Summary Record, Record 3 = Name Record
    # 数据从 Record 4 (字节偏移 3072，1-based f64 地址 385) 开始
    cur_word = 385

    with tempfile.TemporaryDirectory(dir=target_path.parent) as staging:
        tmp_path = Path(staging) / "slice.bsp.tmp"
        with tmp_path.open("wb") as out:
            # 预留前 3 个 1024 字节控制记录
            out.write(b"\x00" * 3072)

            for tid, seg_name in VEDIC_TARGETS:
                seg = src_segments[tid]
                init, intlen = seg.init, seg.intlen
                start_addr, rsize, nrec = seg.start_addr, seg.rsize, seg.nrec
                req_t0, req_t1 = _window(start_year, end_year, births, tid)
                idx_start = max(0, math.floor((req_t0 - init) / intlen))
                idx_end = min(nrec - 1, math.ceil((req_t1 - init) / intlen))
                count = idx_end - idx_start + 1
                slice_init = init + idx_start * intlen
                slice_t1 = slice_init + count * intlen

                byte_start = (start_addr - 1 + idx_start * rsize) * 8
                byte_end = byte_start + count * rsize * 8 - 1
                logger.info(
                    "拉取 NAIF %3d (%s): %d 条记录 (%.2f MB)...",
                    tid,
                    seg_name,
                    count,
                    (byte_end - byte_start + 1) / 1e6,
                )
                payload = reader(byte_start, byte_end)
                trailer = struct.pack("<4d", slice_init, intlen, float(rsize), float(count))

                out.write(payload)
                out.write(trailer)

                seg_words = count * rsize + 4
                seg_start_word = cur_word
                seg_end_word = cur_word + seg_words - 1
                cur_word += seg_words
                summaries.append(
                    (
                        slice_init,
                        slice_t1,
                        tid,
                        seg.center,
                        1,
                        2,
                        seg_start_word,
                        seg_end_word,
                        seg_name,
                    )
                )

            # 按 1024 字节边界补齐末尾
            cur_bytes = out.tell()
            rem = cur_bytes % 1024
            if rem != 0:
                out.write(b"\x00" * (1024 - rem))

            # 写入 Record 1: File Record
            file_rec = bytearray(1024)
            locifn = (
                f"NASA JPL DE431 {start_year}-{end_year} Vedic SPK (Public Domain)"
                .encode("ascii")
                .ljust(60)[:60]
            )
            file_rec[0:88] = struct.pack("<8sii60siii", b"DAF/SPK ", 2, 6, locifn, 2, 2, cur_word)
            file_rec[88:96] = b"LTL-IEEE"
            file_rec[699:727] = b"FTPSTR:\r:\n:\r\n:\r\x00:\x81:\x10\xce:ENDFTP"
            out.seek(0)
            out.write(file_rec)

            # 写入 Record 2: Summary Record
            sum_rec = bytearray(1024)
            sum_rec[0:24] = struct.pack("<ddd", 0.0, 0.0, float(len(summaries)))
            pos = 24
            for t0, t1, tid, center, frame, dtype, s_addr, e_addr, _ in summaries:
                sum_rec[pos : pos + 40] = struct.pack(
                    "<dd6i", t0, t1, tid, center, frame, dtype, s_addr, e_addr
                )
                pos += 40
            out.seek(1024)
            out.write(sum_rec)

            # 写入 Record 3: Name Record
            name_rec = bytearray(b" " * 1024)
            pos = 0
            for *_, seg_name in summaries:
                encoded = seg_name.encode("ascii").ljust(40)[:40]
                name_rec[pos : pos + 40] = encoded
                pos += 40
            out.seek(2048)
            out.write(name_rec)

        digest = verify_slice(tmp_path, start_year, end_year, births=births, sha256=sha256)
        size = tmp_path.stat().st_size
        os.replace(tmp_path, target_path)

    logger.info("已生成 DE431 裁剪星历: %s (%.2f MB, sha256=%s)", target_path, size / 1e6, digest)
    return size, digest


def main() -> int:
    logging.basicConfig(level=logging.INFO, format="%(levelname)s: %(message)s")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target", type=Path, help="默认按窗口命名，不覆盖其他窗口")
    parser.add_argument("--start-year", type=int, help="星历起年，默认 1800")
    parser.add_argument("--end-year", type=int, help="星历止年，默认 2200")
    parser.add_argument("--birth-start-year", type=int, help="出生起年，自动预留大运所需星历")
    parser.add_argument("--birth-end-year", type=int, help="出生止年，含该年")
    parser.add_argument("--sha256", help="额外比对可信的裁剪结果 SHA-256")
    parser.add_argument(
        "--source-file",
        type=Path,
        help="本地已下载的 de431_part-2.bsp 路径（省略时从 NASA NAIF 经 HTTP Range 拉取）",
    )
    parser.add_argument(
        "--verify-only",
        action="store_true",
        help="校验结构、天体段、覆盖范围及已提供或锁定的 SHA-256",
    )
    parser.add_argument(
        "--force",
        action="store_true",
        help="即使目标文件已存在且校验通过也重新生成",
    )
    args = parser.parse_args()
    births = args.birth_start_year is not None or args.birth_end_year is not None
    if births:
        if (
            args.start_year is not None
            or args.end_year is not None
            or args.birth_start_year is None
            or args.birth_end_year is None
        ):
            parser.error("请成对指定出生年份，不可与星历年份混用")
        start, end = args.birth_start_year, args.birth_end_year
    else:
        start = 1800 if args.start_year is None else args.start_year
        end = 2200 if args.end_year is None else args.end_year
    label = "birth_" if births else ""
    default = DEFAULT_TARGET.with_name(f"de431_{label}{start}_{end}.bsp")
    target = (args.target or default).expanduser().resolve()
    try:
        _window(start, end, births, 301)
        if args.verify_only or (target.is_file() and not args.force):
            verify_slice(target, start, end, births=births, sha256=args.sha256)
            return 0
        build_de431_slice(
            target,
            start_year=start,
            end_year=end,
            local_source=args.source_file,
            births=births,
            sha256=args.sha256,
        )
    except (De431InstallError, OSError) as exc:
        logger.error("%s", exc)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
