#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""在桌面生成 wereadCraft 的 Windows 快捷方式（.lnk）。

用途：给 F:\\_workspace\\liuyang\\weread-rs\\deliverables\\wereadCraft.exe 建桌面快捷方式。
做法：直接按 MS-SHLLINK 规范写二进制 .lnk（不依赖 WScript.Shell COM），
      写完再用 Shell 的 IShellLinkW 回读校验目标路径/参数一致。

输入：无（路径在本脚本内常量定义，换机器改 TARGET_EXE / DESKTOP 即可）。
输出：%USERPROFILE%\\Desktop\\wereadCraft.lnk
参数：--verify-only 只回读已有快捷方式不重写。

复现：python scripts/make_shortcut.py
"""
import ctypes
import os
import struct
import sys
from ctypes import wintypes

TARGET_EXE = r"F:\_workspace\liuyang\weread-rs\deliverables\wereadCraft.exe"
WORK_DIR = os.path.dirname(TARGET_EXE)
NAME = "wereadCraft 微信读书桌面端"
LNK_NAME = "wereadCraft.lnk"


def desktop_dir() -> str:
    # 用 USERPROFILE 拼桌面；若被 OneDrive 重定向，SHGetKnownFolderPath 才准
    buf = ctypes.create_unicode_buffer(260)
    # CSIDL_DESKTOPDIRECTORY = 0x10
    if ctypes.windll.shell32.SHGetFolderPathW(None, 0x10, None, 0, buf) == 0 and buf.value:
        return buf.value
    return os.path.join(os.environ["USERPROFILE"], "Desktop")


def pidl_for(path: str) -> bytes:
    """用 SHParseDisplayName 取目标文件 PIDL 字节（链路目标 IDList 用）。"""
    shell32 = ctypes.windll.shell32
    ole32 = ctypes.windll.ole32
    ole32.CoInitialize(None)
    pidl = ctypes.c_void_p()
    hr = shell32.SHParseDisplayName(wintypes.LPCWSTR(path), None, ctypes.byref(pidl), 0, None)
    if hr != 0:
        raise OSError(f"SHParseDisplayName failed {hr:#x}")
    try:
        size = shell32.ILGetSize(pidl)
        return ctypes.string_at(pidl, size)
    finally:
        shell32.ILFree(pidl)


def build_lnk(target: str, workdir: str, name: str, icon: str) -> bytes:
    """按 MS-SHLLINK 生成 .lnk：Header + LinkTargetIDList + LinkInfo + StringData + 终止块。"""
    # ---- ShellLinkHeader (76 bytes) ----
    flags = 0x00000001 | 0x00000002 | 0x00000004 | 0x00000010 | 0x00000040 | 0x00000080
    # HasLinkTargetIDList | HasLinkInfo | HasName | HasWorkingDir | HasIconLocation | IsUnicode
    header = struct.pack("<I", 0x4C)
    header += bytes.fromhex("0114020000000000C000000000000046")  # CLSID_ShellLink
    header += struct.pack("<II", flags, 0)  # LinkFlags, FileAttributes
    header += b"\x00" * 24  # Creation/Access/Write time
    header += struct.pack("<I", 0)  # FileSize
    header += struct.pack("<i", 0)  # IconIndex
    header += struct.pack("<I", 1)  # ShowCommand = SW_SHOWNORMAL
    header += struct.pack("<H", 0)  # HotKey
    header += b"\x00" * 10  # Reserved 区共 10 字节（对照系统现有 .lnk 76 字节头）
    assert len(header) == 76, len(header)

    # ---- LinkTargetIDList ----
    pidl = pidl_for(target)
    # 实测对照系统 .lnk：IDListSize 只统计 IDList 本身字节数，不含这 2 字节长度字段
    idlist = struct.pack("<H", len(pidl)) + pidl

    # ---- LinkInfo ----
    label = "OS".encode("ascii") + b"\x00"
    vol = struct.pack("<IIII", 0x10 + len(label), 3, 0, 0x10) + label
    local_base = target.encode("mbcs") + b"\x00"
    suffix = b"\x00"
    li_size = 0x1C + len(vol) + len(local_base) + len(suffix)
    li_off_local = 0x1C + len(vol)
    li_off_suffix = li_off_local + len(local_base)
    link_info = struct.pack("<IIIIIII", li_size, 0x1C, 1, 0x1C, li_off_local, 0, li_off_suffix)
    link_info += vol + local_base + suffix
    assert len(link_info) == li_size

    # ---- StringData ----
    def ustr(s: str) -> bytes:
        return struct.pack("<H", len(s)) + s.encode("utf-16le")

    strings = ustr(name) + ustr(workdir) + ustr(icon)
    # ---- ExtraData 终止块 ----
    return header + idlist + link_info + strings + b"\x00\x00\x00\x00"


def verify_lnk(path: str):
    """用 Shell 的 IShellLinkW + IPersistFile 回读快捷方式，返回 (target, workdir, desc, icon)。"""
    ole32 = ctypes.windll.ole32
    ole32.CoInitialize(None)

    class GUID(ctypes.Structure):
        _fields_ = [("d1", wintypes.DWORD), ("d2", wintypes.WORD),
                    ("d3", wintypes.WORD), ("d4", ctypes.c_ubyte * 8)]

    def guid(s: str) -> GUID:
        u = s.strip("{}")
        p = u.split("-")
        g = GUID()
        g.d1 = int(p[0], 16)
        g.d2 = int(p[1], 16)
        g.d3 = int(p[2], 16)
        for i, byte in enumerate(bytes.fromhex(p[3] + p[4])):
            g.d4[i] = byte
        return g

    clsid_link = guid("00021401-0000-0000-C000-000000000046")
    iid_shelllink = guid("000214F9-0000-0000-C000-000000000046")  # IShellLinkW
    iid_persist = guid("0000010b-0000-0000-C000-000000000046")  # IPersistFile

    punk = ctypes.c_void_p()
    hr = ole32.CoCreateInstance(ctypes.byref(clsid_link), None, 1,
                                ctypes.byref(iid_shelllink), ctypes.byref(punk))
    if hr != 0:
        raise OSError(f"CoCreateInstance ShellLink failed {hr:#x}")

    def method(obj, idx, restype, *argtypes):
        vtbl = ctypes.cast(obj, ctypes.POINTER(ctypes.POINTER(ctypes.c_void_p))).contents
        fn = ctypes.WINFUNCTYPE(restype, ctypes.c_void_p, *argtypes)(vtbl[idx])
        return fn

    # IShellLinkW::QueryInterface(this, riid, ppv) -> idx 0
    ppf = ctypes.c_void_p()
    qi = method(punk, 0, ctypes.c_long, ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p))
    hr = qi(punk, ctypes.byref(iid_persist), ctypes.byref(ppf))
    if hr != 0:
        raise OSError(f"QI IPersistFile failed {hr:#x}")

    # IPersistFile: 0 QI,1 AddRef,2 Release,3 GetClassID,4 IsDirty,5 Load,6 Save,...
    load = method(ppf, 5, ctypes.c_long, wintypes.LPCWSTR, wintypes.DWORD)
    hr = load(ppf, path, 0)
    if hr != 0:
        raise OSError(f"IPersistFile::Load failed {hr:#x}")

    buf = ctypes.create_unicode_buffer(520)
    getpath = method(punk, 3, ctypes.c_long, wintypes.LPWSTR, ctypes.c_int, ctypes.c_void_p, wintypes.DWORD)
    getpath(punk, buf, 520, None, 0)
    target = buf.value

    buf2 = ctypes.create_unicode_buffer(520)
    getwd = method(punk, 8, ctypes.c_long, wintypes.LPWSTR, ctypes.c_int)
    getwd(punk, buf2, 520)
    workdir = buf2.value

    buf3 = ctypes.create_unicode_buffer(520)
    getdesc = method(punk, 6, ctypes.c_long, wintypes.LPWSTR, ctypes.c_int)
    getdesc(punk, buf3, 520)
    desc = buf3.value

    buf4 = ctypes.create_unicode_buffer(520)
    iconidx = ctypes.c_int(0)
    geticon = method(punk, 16, ctypes.c_long, wintypes.LPWSTR, ctypes.c_int, ctypes.POINTER(ctypes.c_int))
    geticon(punk, buf4, 520, ctypes.byref(iconidx))
    return target, workdir, desc, buf4.value, iconidx.value


def main() -> int:
    if "--verify-only" not in sys.argv:
        lnk = os.path.join(desktop_dir(), LNK_NAME)
        print("desktop:", desktop_dir())
        print("lnk    :", lnk)
        if not os.path.isfile(TARGET_EXE):
            print("ERROR: target exe missing:", TARGET_EXE)
            return 1
        data = build_lnk(TARGET_EXE, WORK_DIR, NAME, TARGET_EXE)
        with open(lnk, "wb") as f:
            f.write(data)
        print("written:", len(data), "bytes")
    else:
        lnk = os.path.join(desktop_dir(), LNK_NAME)

    if not os.path.isfile(lnk):
        print("ERROR: lnk missing:", lnk)
        return 1
    target, workdir, desc, icon, idx = verify_lnk(lnk)
    print("readback target :", target)
    print("readback workdir:", workdir)
    print("readback desc   :", desc)
    print("readback icon   :", icon, "idx", idx)
    ok = (os.path.normcase(os.path.normpath(target)) == os.path.normcase(os.path.normpath(TARGET_EXE))
          and os.path.isfile(target))
    print("verify:", "OK" if ok else "MISMATCH")
    return 0 if ok else 2


if __name__ == "__main__":
    raise SystemExit(main())
