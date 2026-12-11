"""Compatibility with result files written before the rename (AIX -> Deem).

Old files keep the names developer_*_batch_aix*.json and "lang": "aix"; new runs write *_batch_deem*.json.
rp(path) returns the new path if it exists, otherwise the old one; rglob(pattern) globs both spellings;
canon_lang maps the old language name to the new one (`--lang aix` still works).
"""
import glob as _glob
import os


def _old(p):
    return str(p).replace("_batch_deem", "_batch_aix")


def rp(p):
    if os.path.exists(p):
        return p
    o = _old(p)
    return o if os.path.exists(o) else p


def rglob(pattern):
    out = list(_glob.glob(pattern))
    o = _old(pattern)
    if o != str(pattern):
        out += [f for f in _glob.glob(o) if f not in out]
    return out


def canon_lang(x):
    return "deem" if x == "aix" else x


def is_deem(x):
    return x in ("deem", "aix")
