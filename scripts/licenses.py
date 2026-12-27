#!/usr/bin/env python3
"""Writes app/src/main/assets/licenses.txt: what the APK contains besides the app's own code.

Run it after changing a dependency. The Rust crates are read from Cargo.lock; the Android
libraries are listed below by hand, since they all share one license.
"""
import collections, json, os, re, subprocess

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
TARGET = "aarch64-linux-android"
ANDROID = "AndroidX (Activity, Compose, Core, Lifecycle, Media3, ProfileInstaller), Kotlin, kotlinx.coroutines, Guava, JSpecify, Error Prone annotations"

def cargo(*a):
    return subprocess.run(["cargo", *a], cwd=ROOT, check=True, capture_output=True, text=True).stdout

used = {tuple(l.split()[:2]) for l in cargo("tree", "-p", "lunar-bridge", "--target", TARGET, "-e", "normal", "--prefix", "none", "--locked").splitlines() if l.strip()}
packages = [p for p in json.loads(cargo("metadata", "--format-version", "1", "--filter-platform", TARGET, "--locked"))["packages"]
            if (p["name"], "v" + p["version"]) in used and p["source"]]
texts, holders, names, apache = collections.OrderedDict(), {}, [], None

def add(text, who):
    text = text.replace("\r\n", "\n").strip()
    texts.setdefault(re.sub(r"\s+", " ", text), [text, []])[1].append(who)

for p in sorted(packages, key=lambda p: (p["name"] != "rustypipe", p["name"])):
    who = f"{p['name']} {p['version']}"
    names.append(f"{who} ({p['license']})")
    d = os.path.dirname(p["manifest_path"])
    found = [f for f in sorted(os.listdir(d)) if re.match(r"(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)", f, re.I) and os.path.isfile(os.path.join(d, f))]
    for f in found:
        text = open(os.path.join(d, f), encoding="utf-8", errors="replace").read()
        if "Apache License" in text[:400] and "Version 2.0" in text[:600] and len(text) > 9000:
            apache = apache or text
            continue  # Given once, below.
        add(text, who)
    if not found:
        add(f"Copyright (c) {', '.join(p['authors']) or 'the ' + p['name'] + ' authors'}\nLicensed under {p['license']}.", who)
    if p["name"] == "audiopus_sys":
        add(open(os.path.join(d, "opus", "COPYING"), encoding="utf-8").read(), "libopus")
    if p["name"] == "rquickjs-sys":
        add(open(os.path.join(d, "quickjs", "LICENSE"), encoding="utf-8").read(), "QuickJS")

out = ["Lunar Light Music for Android",
       "Copyright (c) 2026 AYULAR. The source code is under the MIT License: https://github.com/AYULAR/Lunar-Light-Music-Android",
       "This app contains rustypipe, which is under the GNU General Public License version 3. The app as a whole (the APK) is therefore distributed under the GNU General Public License version 3. Its text follows below.",
       open(os.path.join(ROOT, "LICENSE"), encoding="utf-8").read().strip(),
       "Android libraries, under the Apache License 2.0:\n" + ANDROID,
       "Rust libraries:\n" + "\n".join(names)]
for text, who in texts.values():
    out += ["――――――――\n" + ", ".join(who), text]
out += ["――――――――\nApache License 2.0", apache.strip()]
path = os.path.join(ROOT, "app/src/main/assets/licenses.txt")
os.makedirs(os.path.dirname(path), exist_ok=True)
open(path, "w", encoding="utf-8").write("\n\n".join(out) + "\n")
print(f"{path}: {len(packages)} crates, {len(texts)} texts, {os.path.getsize(path) // 1024} KiB")
