#!/usr/bin/env python3
"""Package native desktop and terminal binaries without rebuilding them."""
import argparse
import hashlib
import platform
import shutil
import subprocess
import tarfile
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


def package(binaries, output, version, arch):
    output.mkdir(parents=True, exist_ok=True)
    artifacts = []
    with tempfile.TemporaryDirectory(prefix="nori-package-") as temporary:
        work = Path(temporary)
        for client in ("desktop", "cli"):
            name = f"nori-{client}-{version}-linux-{arch}"
            stage = work / name
            stage.mkdir()
            binary = binaries / f"nori-{client}"
            shutil.copy2(binary, stage / binary.name)
            shutil.copy2(ROOT / "LICENSE", stage / "LICENSE")
            folder = "nori" if client == "desktop" else "nori-terminal"
            (stage / "README.txt").write_text(
                "nori music\nhttps://github.com/norifm/nori\n\n"
                + f"Run ./{binary.name} or install it on your PATH.\n"
                + f"Its data is in $XDG_DATA_HOME/{folder} if XDG_DATA_HOME is set, else in ~/.local/share/{folder}.\n"
                + ("Up to 1.3.0 the terminal used the desktop's nori folder too; it now starts in its own, empty.\n" if client == "cli" else ""))
            archive = output / f"{name}.tar.gz"
            with tarfile.open(archive, "w:gz") as tar:
                tar.add(stage, arcname=name)
            artifacts.append(archive)
            if Path("/etc/debian_version").exists():
                deb_arch = {"x86_64": "amd64", "aarch64": "arm64"}[arch]
                deb_version = version.replace("-", "~", 1)
                deb = work / f"deb-{client}"
                (deb / "usr/bin").mkdir(parents=True)
                (deb / "DEBIAN").mkdir()
                shutil.copy2(binary, deb / "usr/bin" / binary.name)
                if client == "desktop":
                    packaging = ROOT / "packaging/linux"
                    applications = deb / "usr/share/applications"
                    applications.mkdir(parents=True)
                    shutil.copy2(packaging / "com.norifm.nori.desktop", applications / "com.norifm.nori.desktop")
                    metainfo = deb / "usr/share/metainfo"
                    metainfo.mkdir(parents=True)
                    shutil.copy2(packaging / "com.norifm.nori.metainfo.xml", metainfo / "com.norifm.nori.metainfo.xml")
                    icons = deb / "usr/share/icons/hicolor/512x512/apps"
                    icons.mkdir(parents=True)
                    shutil.copy2(packaging / "com.norifm.nori.png", icons / "com.norifm.nori.png")
                doc = deb / f"usr/share/doc/nori-{client}"
                doc.mkdir(parents=True)
                shutil.copy2(ROOT / "LICENSE", doc / "copyright")
                shutil.copy2(stage / "README.txt", doc / "README")
                metadata = work / f"metadata-{client}/debian"
                metadata.mkdir(parents=True)
                (metadata / "control").write_text(f"Source: nori-{client}\n\nPackage: nori-{client}\nArchitecture: any\n")
                deps = subprocess.check_output(["dpkg-shlibdeps", "-O", str(deb / "usr/bin" / binary.name)], cwd=metadata.parent, text=True).strip().split("=", 1)[1]
                if client == "desktop":
                    deps += ", libegl1, libgl1, libxkbcommon0, libwayland-client0, libwayland-cursor0, libwayland-egl1, libx11-6, libxrandr2, libxi6, libxcursor1, libx11-xcb1"
                (deb / "DEBIAN/control").write_text(
                    f"Package: nori-{client}\nVersion: {deb_version}\nArchitecture: {deb_arch}\nMaintainer: nori <filipton@users.noreply.github.com>\n"
                    f"Depends: {deps}\nSection: sound\nPriority: optional\nHomepage: https://norifm.com\nDescription: nori music {client} client\n")
                artifact = output / f"nori-{client}_{version}_{deb_arch}.deb"
                subprocess.run(["dpkg-deb", "--root-owner-group", "--build", str(deb), str(artifact)], check=True)
                artifacts.append(artifact)
    sums = output / f"SHA256SUMS-linux-{arch}"
    sums.write_text("".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in artifacts))


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--binaries", type=Path, default=ROOT / "target/dist")
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--version", required=True)
    p.add_argument("--arch", choices=("aarch64", "x86_64"))
    a = p.parse_args()
    package(a.binaries, a.output, a.version, a.arch or platform.machine())
