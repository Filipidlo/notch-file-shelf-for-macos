#!/usr/bin/env python3
"""Writes linker stubs (.tbd: just library paths and symbol names) so the app
can be linked away from a Mac. Usage: make-stubs.py OUT ZIG_LIBSYSTEM_TBD SYMBOL_FILE..."""
import os, re, sys

out, zig, *lists = sys.argv[1:]
RULES = [
    (r"_k?CGImageSource", "ImageIO"), (r"_CG[A-Z]", "CoreGraphics"), (r"_k?CF[A-Z]", "CoreFoundation"),
    (r"_k?CA[A-Z]", "QuartzCore"), (r"_NSHomeDirectory$", "Foundation"),
    (r"_NS(Pasteboard|Application|Workspace|Appearance)", "AppKit"), (r"_(objc|class|sel|ivar|object)_", "objc"),
]
VERSION_C = {"AppKit", "Foundation"}
FRAMEWORKS = """AppKit Foundation CoreFoundation CoreGraphics QuartzCore ImageIO ServiceManagement CoreText
CoreImage CoreVideo CoreData CloudKit Metal IOSurface Security UniformTypeIdentifiers""".split()

known = set(re.findall(r"[\w$]+", open(zig).read()))
libs = {}
for sym in sorted({s for f in lists for s in open(f).read().split()}):
    lib = next((l for r, l in RULES if re.match(r, sym)), "System")
    if lib == "System" and sym not in known:
        sys.exit(f"unknown symbol {sym}: add a rule for its framework")
    libs.setdefault(lib, []).append(sym)

def write(path, install, syms):
    path = f"{out}/{path}"
    os.makedirs(os.path.dirname(path), exist_ok=True)
    t = "[ x86_64-macos, arm64-macos ]"
    names = ", ".join(f"'{s}'" for s in syms)
    exports = f"exports:\n  - targets: {t}\n    symbols: [ {names} ]\n" if syms else ""
    with open(path, "w") as f:
        f.write(f"--- !tapi-tbd\ntbd-version: 4\ntargets: {t}\ninstall-name: '{install}'\n{exports}...\n")

for f in FRAMEWORKS:
    v = "C" if f in VERSION_C else "A"
    base = f"/System/Library/Frameworks/{f}.framework"
    write(f"{base}/{f}.tbd", f"{base}/Versions/{v}/{f}", libs.get(f, []))
write("usr/lib/libobjc.tbd", "/usr/lib/libobjc.A.dylib", libs.get("objc", []))
write("usr/lib/libiconv.tbd", "/usr/lib/libiconv.2.dylib", [])
for n in ("System", "c", "m"):
    write(f"usr/lib/lib{n}.tbd", "/usr/lib/libSystem.B.dylib", libs.get("System", []))
