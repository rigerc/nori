#!/usr/bin/env python3
"""Build and verify desktop/CLI packages locally or on one native worker."""
import argparse
import os
import platform
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
PLATFORMS = ("linux-aarch64", "linux-x86_64")
ARCHES = {"aarch64": "aarch64", "x86_64": "x86_64"}


def run(*args, **kwargs):
    print("+ " + " ".join(str(arg) for arg in args), flush=True)
    subprocess.run([str(arg) for arg in args], check=True, **kwargs)


def native(workspace, output, target_platform, jobs, test, package_only, target_dir, binaries=None, compile_into=None,
           flatpak="with"):
    """Builds and packages `target_platform` on this worker. `compile_into`: only compiles, cross-compiling a
    Linux of another architecture, and leaves the binaries there; `binaries`: packages those instead.
    `flatpak`: "with" the other packages, "without" it, or "only" it (for another architecture too)."""
    arch = target_platform.split("-", 1)[1]
    cross = arch != ARCHES[platform.machine()]
    if platform.system() != "Linux" or (cross and compile_into is None and flatpak != "only"):
        raise SystemExit(f"{target_platform} requires a matching native worker")
    environment = dict(os.environ)
    target_dir = Path(environment.get("CARGO_TARGET_DIR", target_dir)).resolve()
    environment["CARGO_TARGET_DIR"] = str(target_dir)
    target = f"{arch}-unknown-linux-gnu" if cross else None
    if cross:
        gnu = f"{arch}-linux-gnu"
        variable = target.replace("-", "_")
        environment.update({f"CARGO_TARGET_{variable.upper()}_LINKER": f"{gnu}-gcc", f"CC_{variable}": f"{gnu}-gcc",
                            f"CXX_{variable}": f"{gnu}-g++", "PKG_CONFIG_ALLOW_CROSS": "1",
                            f"PKG_CONFIG_PATH_{variable}": f"/usr/lib/{gnu}/pkgconfig:/usr/share/pkgconfig"})
    cargo_target = ["--target", target] if target else []
    built = target_dir / target / "dist" if target else target_dir / "dist"
    if not package_only:
        # Linux's own code (MPRIS, ALSA, X11) is tested only here.
        if test and not cross:
            run("cargo", "test", "--locked", f"-j{jobs}", "-p", "nori-cli", "-p", "nori-desktop", "-p", "nori-mpris",
                "-p", "nori-output-cpal", "--", "--test-threads=1", cwd=workspace, env=environment)
        run("cargo", "build", "--locked", "--profile", "dist", f"-j{jobs}", *cargo_target,
            "-p", "nori-cli", "-p", "nori-desktop", cwd=workspace, env=environment)
    if compile_into is not None:
        for client in ("nori-cli", "nori-desktop"):
            shutil.copy2(built / client, Path(compile_into) / client)
        return
    binaries = Path(binaries) if binaries else built
    version = re.search(r'^version = "([^"]+)"', (workspace / "Cargo.toml").read_text(), re.M).group(1)
    linux = ["dbus-run-session", "--", sys.executable, ROOT / "tools/host-release/linux.py",
             "--binaries", binaries, "--version", version, "--arch", arch, "--output", output]
    if flatpak == "only":
        run(*linux, "--only", "flatpak", env=environment)
        return
    run(sys.executable, ROOT / "tools/host-release/package.py", "--binaries", binaries,
        "--version", version, "--arch", arch, "--output", output, env=environment)
    run(*linux, *(["--only", "appimage"] if flatpak == "without" else []), env=environment)
    run(sys.executable, ROOT / "tools/host-release/check.py", output, env=environment)


def container(workspace, output, target_platform, jobs, test, package_only):
    arch = target_platform.split("-", 1)[1]
    output.mkdir(parents=True, exist_ok=True)
    command = ["python3", "/tooling/tools/host-release/build.py", "--workspace", "/workspace", "--native",
               "--platform", target_platform, "--output", "/output", "--jobs", str(jobs)]
    if not test:
        command.append("--no-test")
    here = ARCHES[platform.machine()]
    if arch == here or package_only:
        in_linux(here if arch == here else arch, workspace, output, command + (["--package-only"] if package_only else []))
        return
    # Compiled by this machine's own architecture, cross, and the Flatpak made here too (bwrap cannot sandbox
    # under qemu); only the rest of the packaging, which runs the binaries, is emulated.
    with tempfile.TemporaryDirectory(prefix=".binaries-", dir=output.parent) as binaries:
        inside = f"/output/{Path(binaries).name}"
        in_linux(here, workspace, output, command + ["--compile-into", inside])
        in_linux(here, workspace, output, command + ["--package-only", "--flatpak", "only", "--binaries", inside])
        in_linux(arch, workspace, output, command + ["--package-only", "--binaries", inside, "--flatpak", "without"])


def in_linux(arch, workspace, output, command):
    """Runs `command` in the Linux builder of `arch`, emulated when it is not this machine's."""
    docker_platform = {"aarch64": "linux/arm64", "x86_64": "linux/amd64"}[arch]
    image = f"nori-host-build:{arch}"
    cache = f"nori-host-{arch}-cache"
    run("docker", "build", "--platform", docker_platform, "--build-arg", f"NORI_UID={os.getuid()}",
        "--build-arg", f"NORI_GID={os.getgid()}", "-t", image, ROOT / "tools/host-release")
    run("docker", "run", "--rm", "--init", "--privileged", "--platform", docker_platform,
        "--mount", f"type=bind,source={workspace},target=/workspace,readonly",
        "--mount", f"type=bind,source={ROOT},target=/tooling,readonly",
        "--mount", f"type=bind,source={output.parent},target=/output",
        "--mount", f"type=volume,source={cache},target=/cache",
        "--mount", f"type=volume,source=nori-host-{arch}-home,target=/home/build",
        "--env", "CARGO_HOME=/cache/cargo", "--env", "CARGO_TARGET_DIR=/cache/target",
        "--env", "NORI_SUPPORT_URL", "--env", "NORI_STRIPE_KEY",
        "--env", "SCCACHE_DIR=/cache/sccache", "--workdir", "/workspace", image, *command)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--platform", action="append", choices=PLATFORMS, dest="platforms")
    parser.add_argument("--native", action="store_true", help="build only on the current worker, without Docker")
    parser.add_argument("--workspace", type=Path, default=ROOT, help="source checkout to compile")
    parser.add_argument("--source", help="build a committed revision instead of the working tree")
    parser.add_argument("--output", type=Path, default=ROOT / "build/host-release")
    parser.add_argument("--jobs", type=int, choices=range(1, 5), default=min(4, int(os.environ.get("CARGO_BUILD_JOBS", "4"))))
    parser.add_argument("--no-test", action="store_true")
    parser.add_argument("--package-only", action="store_true", help="package already built binaries and verify them")
    parser.add_argument("--preflight", action="store_true", help="check requirements before building")
    parser.add_argument("--compile-into", help=argparse.SUPPRESS)
    parser.add_argument("--binaries", help=argparse.SUPPRESS)
    parser.add_argument("--flatpak", choices=("with", "without", "only"), default="with", help=argparse.SUPPRESS)
    args = parser.parse_args()
    selected = args.platforms or list(PLATFORMS)
    if args.native and not args.platforms:
        parser.error("--native requires --platform")
    if not args.native and not shutil.which("docker"):
        parser.error("local cross-platform packages need Docker")
    if args.preflight:
        return
    output = args.output.resolve()
    workspace = args.workspace.resolve()
    target_dir = workspace / "target"
    with tempfile.TemporaryDirectory(prefix="nori-host-source-") as directory:
        if args.source:
            archive = subprocess.check_output(["git", "archive", args.source], cwd=workspace)
            workspace = Path(directory)
            run("tar", "-xf", "-", "-C", workspace, input=archive)
        for target_platform in selected:
            target_output = output / target_platform
            if args.native:
                native(workspace, target_output, target_platform, args.jobs, not args.no_test, args.package_only, target_dir,
                       args.binaries, args.compile_into, args.flatpak)
            else:
                container(workspace, target_output, target_platform, args.jobs, not args.no_test, args.package_only)
    print(f"Desktop and CLI packages: {output}")


if __name__ == "__main__":
    main()
