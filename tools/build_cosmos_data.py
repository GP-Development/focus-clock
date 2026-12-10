#!/usr/bin/env python3
"""Builds assets/cosmos/cosmos.fcos from pinned public catalogues (ADR-0013). Standard library only.

Usage (run in an empty scratch directory, never from inside the downloaded data):
    python3 -I tools/build_cosmos_data.py --download <empty dir>     # fetch + verify pinned sources
    python3 -I tools/build_cosmos_data.py --src <dir> --out assets/cosmos/cosmos.fcos

Security: every input is verified against a pinned SHA-256 *before* it is parsed; downloads only come from the two
allow-listed hosts below over HTTPS with a size cap; no input is ever executed. The output is a flat, checksummed binary
(format: crates/focus-cosmos/src/data.rs) that the application parses with bounds checks.
"""
import argparse, csv, hashlib, json, math, os, re, struct, sys, urllib.request, zlib

RAW = "https://raw.githubusercontent.com"
SOURCES = {  # name -> (url, sha256, max bytes)
    "hyg.csv": (RAW + "/astronexus/HYG-Database/main/hyg/CURRENT/hygdata_v41.csv",
                "d9f69fd86bbf90a4e4d52b4c5c53eacfa6dfc0bfdef85bfd94f095e0bebe4ebd", 40_000_000),
    "constellations.json": (RAW + "/ofrohn/d3-celestial/master/data/constellations.json",
                "ab4ae692027cbc042c0d6791a84456a65eb7c55656107fd00c58ff6e55d4d8b2", 1_000_000),
    "constellations.lines.json": (RAW + "/ofrohn/d3-celestial/master/data/constellations.lines.json",
                "294f66bef5d5cf50b1e17f16d2efa1d97a15131612c68dd935adef6e7373e13c", 1_000_000),
    "dsos.20.json": (RAW + "/ofrohn/d3-celestial/master/data/dsos.20.json",
                "2a723985ede6e3514df99773e126a34cb3ceeadb24340f2eb6b81e7bf86d21c0", 25_000_000),
    "dsonames.json": (RAW + "/ofrohn/d3-celestial/master/data/dsonames.json",
                "251914f7c2d0bb4a6dc41bc2d333fde3c578939979d3d6ab0157a5b7cdde3741", 1_000_000),
}
MAG_LIMIT = 7.5       # include every star at least this bright ...
DIST_LIMIT_PC = 100.0  # ... and every star this close
DSO_MAG_LIMIT = 9.5
DSO_DESIG = re.compile(r"^(M|NGC|IC|C|Cr|Mel|Col)\s*\d+", re.I)
SPECT = "OBAFGKM"
GREEK = {"Alp": "α", "Bet": "β", "Gam": "γ", "Del": "δ", "Eps": "ε", "Zet": "ζ", "Eta": "η", "The": "θ", "Iot": "ι",
         "Kap": "κ", "Lam": "λ", "Mu": "μ", "Nu": "ν", "Xi": "ξ", "Omi": "ο", "Pi": "π", "Rho": "ρ", "Sig": "σ",
         "Tau": "τ", "Ups": "υ", "Phi": "φ", "Chi": "χ", "Psi": "ψ", "Ome": "ω"}
DSO_TYPES = {"g": 0, "s": 0, "s0": 0, "e": 0, "i": 0, "gg": 0, "sd": 0, "oc": 1, "gc": 2, "pn": 3, "en": 4, "bn": 4,
             "sfr": 4, "rn": 5, "snr": 6}


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def download(dest):
    os.makedirs(dest, exist_ok=True)
    if os.listdir(dest):
        sys.exit("download directory must be empty")
    for name, (url, digest, cap) in SOURCES.items():
        req = urllib.request.Request(url, headers={"User-Agent": "cosmos-data-build"})
        with urllib.request.urlopen(req, timeout=120) as r:
            data = r.read(cap + 1)
        if len(data) > cap:
            sys.exit(f"{name}: larger than the {cap} byte cap")
        path = os.path.join(dest, name)
        with open(path, "wb") as f:
            f.write(data)
        if sha256(path) != digest:
            sys.exit(f"{name}: SHA-256 mismatch — upstream changed; review before updating the pin")
        print("ok", name, len(data))


def num(x):
    try:
        v = float(x)
        return v if math.isfinite(v) else None
    except (TypeError, ValueError):
        return None


def clean(s, cap):
    s = "".join(ch for ch in s if ch.isprintable())
    return s.strip()[:cap]


def section(tag, payload):
    return tag.encode(), payload


def build_stars(rows):
    recs, names = [], []
    for r in rows:
        if r["id"] == "0":
            continue  # Sol is not a catalogue star
        mag, dist = num(r["mag"]), num(r["dist"])
        ra_h, dec = num(r["ra"]), num(r["dec"])
        if mag is None or ra_h is None or dec is None:
            continue
        known = dist is not None and 0.0 < dist < 99999.0
        if not (mag <= MAG_LIMIT or (known and dist <= DIST_LIMIT_PC)):
            continue
        ci = num(r["ci"])
        sp = r["spect"][:1].upper()
        flags = 0 if known else 1
        idx = len(recs)
        recs.append(struct.pack("<fffhhBBH", ra_h * 15.0, dec, dist if known else 0.0,
                                int(round(max(-3000, min(3000, mag * 100)))),
                                int(round(ci * 1000)) if ci is not None and -1 < ci < 4 else -32768,
                                SPECT.find(sp) if sp in SPECT else 7, flags, 0))
        proper = clean(r["proper"], 24)
        bayer = r["bayer"]
        if proper:
            names.append((idx, proper))
        elif bayer and mag <= 4.6 and r["con"]:
            names.append((idx, clean(GREEK.get(bayer, bayer) + " " + r["con"], 24)))
    stars = struct.pack("<I", len(recs)) + b"".join(recs)
    nm = struct.pack("<I", len(names)) + b"".join(
        struct.pack("<IB", i, len(n.encode())) + n.encode() for i, n in names)
    return stars, nm, len(recs), len(names)


def build_constellations(src):
    info = {f["id"]: f for f in json.load(open(os.path.join(src, "constellations.json")))["features"]}
    lines = {f["id"]: f for f in json.load(open(os.path.join(src, "constellations.lines.json")))["features"]}
    out = [struct.pack("<H", len(info))]
    for abbr, f in info.items():
        p = f["properties"]
        name = clean(p["en"], 32).encode()
        lra, ldec = f["geometry"]["coordinates"]
        strokes = lines.get(abbr, {"geometry": {"coordinates": []}})["geometry"]["coordinates"]
        out.append(abbr.encode()[:3].ljust(3) + struct.pack("<B", len(name)) + name +
                   struct.pack("<ffH", lra % 360.0, ldec, len(strokes)))
        for s in strokes:
            out.append(struct.pack("<H", len(s)) + b"".join(struct.pack("<ff", lo % 360.0, la) for lo, la in s))
    return b"".join(out), len(info)


def build_dsos(src):
    feats = json.load(open(os.path.join(src, "dsos.20.json")))["features"]
    names = json.load(open(os.path.join(src, "dsonames.json")))
    keep = []
    for f in feats:
        p = f["properties"]
        t, mag = p.get("type"), num(p.get("mag"))
        if t not in DSO_TYPES or mag is None or mag > DSO_MAG_LIMIT:
            continue
        lon, lat = f["geometry"]["coordinates"]
        dim = num(str(p.get("dim", "")).split("x")[0]) or 0.0
        desig = clean(p.get("desig", f["id"]), 16)
        if not DSO_DESIG.match(desig):
            continue  # drop LDN/vdB/Sh2 etc. catalogue clutter; keep Messier/NGC/IC/Caldwell-style
        common = names.get(f["id"], {}).get("name") or names.get(desig, {}).get("name")
        label = clean(desig + (" " + common if common else ""), 40)
        keep.append((mag, DSO_TYPES[t], lon % 360.0, lat, dim, label))
    keep.sort()
    out = [struct.pack("<I", len(keep))]
    for mag, t, ra, dec, dim, label in keep:
        b = label.encode()
        out.append(struct.pack("<BffhHB", t, ra, dec, int(round(mag * 100)), min(65535, int(dim * 10)), len(b)) + b)
    return b"".join(out), len(keep)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--download")
    ap.add_argument("--src")
    ap.add_argument("--out")
    a = ap.parse_args()
    if a.download:
        download(a.download)
        return
    if not (a.src and a.out):
        sys.exit("need --src and --out (or --download)")
    for name, (_, digest, _) in SOURCES.items():
        if sha256(os.path.join(a.src, name)) != digest:
            sys.exit(f"{name}: SHA-256 mismatch")
    rows = list(csv.DictReader(open(os.path.join(a.src, "hyg.csv"), encoding="utf-8")))
    stars, names, ns, nn = build_stars(rows)
    cons, nc = build_constellations(a.src)
    dsos, nd = build_dsos(a.src)
    secs = [section("STAR", stars), section("NAME", names), section("CONS", cons), section("DSOB", dsos)]
    head = 8 + 16 * len(secs)
    toc, body, off = b"", b"", head
    for tag, payload in secs:
        toc += tag + struct.pack("<III", off, len(payload), zlib.crc32(payload) & 0xFFFFFFFF)
        body += payload
        off += len(payload)
    blob = b"FCOS" + struct.pack("<HH", 1, len(secs)) + toc + body
    with open(a.out, "wb") as f:
        f.write(blob)
    print(f"stars={ns} names={nn} constellations={nc} dsos={nd} bytes={len(blob)} sha256={hashlib.sha256(blob).hexdigest()}")


if __name__ == "__main__":
    main()
