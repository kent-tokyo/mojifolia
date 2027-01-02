#!/usr/bin/env python3
"""Build mojifolia-mcp-<system>.mcpb for the system this runs on: the MCP server,
the models and the licenses in one file that Claude Desktop installs. On macOS it
runs on both Apple silicon and Intel. Needs Rust and the models from
scripts/fetch-models.sh, and the two macOS targets on a Mac.

    build-mcpb.py [out-dir]        # default: out
"""
import json, os, pathlib, re, shutil, subprocess, sys, tempfile, tomllib, zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
NAMES = {"darwin": "macos", "win32": "windows-x64", "linux": "linux-x64"}
MACS = ["aarch64-apple-darwin", "x86_64-apple-darwin"]


def cargo(*args):
    return subprocess.run(["cargo", *args, "--locked", "--manifest-path", ROOT / "bindings/Cargo.toml"],
                          check=True, stdout=subprocess.PIPE, encoding="utf-8").stdout


def build(server):
    suffix = ".exe" if sys.platform == "win32" else ""
    target = pathlib.Path(json.loads(cargo("metadata", "--format-version=1", "--no-deps"))["target_directory"])
    targets = MACS if sys.platform == "darwin" else []
    if sys.platform == "win32":
        # Do not ask for the Visual C++ runtime, which not every computer has.
        os.environ["RUSTFLAGS"] = "-C target-feature=+crt-static"
    cargo("build", "--release", "-p", "mojifolia-mcp", *(f"--target={t}" for t in targets))
    server.mkdir()
    out = server / f"mojifolia-mcp{suffix}"
    if targets:
        built = [target / t / "release/mojifolia-mcp" for t in targets]
        subprocess.run(["lipo", "-create", *built, "-output", out], check=True)
    else:
        shutil.copy2(target / "release" / out.name, out)


def copy_models(folder):
    """The files of the recommended manifest. Returns their credits."""
    manifest = ROOT / "models/local-v6.toml"
    models = tomllib.loads(manifest.read_text(encoding="utf-8"))
    models = [models["detection"], models["orientation"], *models["recognizers"].values()]
    folder.mkdir()
    shutil.copy(manifest, folder)
    for path in (m[k] for m in models for k in ("path", "dict_path") if k in m):
        (folder / path).parent.mkdir(exist_ok=True)
        shutil.copyfile(ROOT / "models" / path, folder / path)
    return "".join(f"- {m['id']}: {m['source']} (revision {m['revision']}), {m['license']}\n" for m in models)


def crate_licenses():
    """The license texts of everything compiled in."""
    targets = [f"--target={t}" for t in MACS] if sys.platform == "darwin" else []
    tree = cargo("tree", "-p", "mojifolia-mcp", "-e", "normal", "--prefix=none", "--format={p}", *targets)
    used = set(re.findall(r"(?m)^(\S+) v(\S+)", tree))
    out = []
    for p in json.loads(cargo("metadata", "--format-version=1"))["packages"]:
        if (p["name"], p["version"]) not in used or p["source"] is None:
            continue
        folder = pathlib.Path(p["manifest_path"]).parent
        texts = [f for f in sorted(folder.iterdir())
                 if f.is_file() and re.match(r"(?i)(licen[sc]e|copying|notice|unlicense)", f.name)]
        out.append(f"{'=' * 72}\n{p['name']} {p['version']}: {p['license']}\n{p['repository'] or ''}\n")
        out += [f"\n{f.read_text(encoding='utf-8', errors='replace').strip()}\n\n" for f in texts]
    return "".join(out)


def main():
    out = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "out").resolve()
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        bundle = pathlib.Path(tmp) / "bundle"
        bundle.mkdir()
        build(bundle / "server")
        credits = copy_models(bundle / "models")
        manifest = json.loads((ROOT / "bindings/mcp/manifest.json").read_text(encoding="utf-8"))
        crate = tomllib.loads((ROOT / "bindings/mcp/Cargo.toml").read_text(encoding="utf-8"))
        manifest["version"] = crate["package"]["version"]
        manifest["compatibility"]["platforms"] = [sys.platform]
        (bundle / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
        for name in ("LICENSE-MIT.txt", "LICENSE-APACHE.txt"):
            shutil.copy(ROOT / name, bundle)
        notice = (ROOT / "NOTICE").read_text(encoding="utf-8")
        start, end = notice.index("Models are not distributed"), notice.index("The table of old and new")
        (bundle / "NOTICE").write_text(
            notice[:start] + "The models in models/ are published by PaddlePaddle and are unchanged. Each\n"
            "dict.txt is the character list taken from the model's inference.yml.\n\n" + credits
            + "\n" + notice[end:] + "\nThe licenses of the Rust crates in the server are in THIRD-PARTY.txt.\n",
            encoding="utf-8")
        (bundle / "THIRD-PARTY.txt").write_text(crate_licenses(), encoding="utf-8")
        file = out / f"mojifolia-mcp-{NAMES[sys.platform]}.mcpb"
        # A bundle is a zip file. Python keeps the mode that makes the server executable.
        with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
            for path in sorted(p for p in bundle.rglob("*") if p.is_file()):
                z.write(path, path.relative_to(bundle))
    print(file)


if __name__ == "__main__":
    main()
