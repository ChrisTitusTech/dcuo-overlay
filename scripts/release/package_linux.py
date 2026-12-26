#!/usr/bin/env python3
"""Package a tested release binary. No game files or user data are included."""
import argparse
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
import urllib.request

ROOT = Path(__file__).resolve().parents[2]
VERSION = tomllib.loads((ROOT / 'Cargo.toml').read_text())['package']['version']
DEPLOY_URL = 'https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-x86_64.AppImage'
DEPLOY_SHA256 = '36afdc02a991409fc418c110ecc23b1d0e89b792b437551d64a165c585efb0a1'
DOCS = (
    'LICENSE',
    'README.md',
    'docs/release-0.1.md',
    'docs/release-0.1.1.md',
    'docs/release-0.1.2.md',
    'docs/release-0.2.0.md',
    'docs/release-0.3.0.md',
    'docs/release-0.4.0.md',
    'docs/steamos.md',
)

INSTALL_SH = '''#!/bin/sh
set -eu

# User-local installer for Linux and SteamOS (no sudo, leaves / read-only).
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PREFIX="${HOME}/.local"
ACTION="install"

while [ "$#" -gt 0 ]; do
    case "$1" in
        --prefix)
            if [ "$#" -lt 2 ]; then
                echo "Error: --prefix requires a directory" >&2
                exit 2
            fi
            PREFIX="$2"
            shift 2
            ;;
        --uninstall)
            ACTION="uninstall"
            shift
            ;;
        -h|--help)
            echo "Usage: ./install.sh [--prefix DIR] [--uninstall]"
            echo "Installs DCUO Companion into DIR (default: ~/.local) with bundled"
            echo "native bridge helpers and a desktop launcher. No sudo required."
            exit 0
            ;;
        *)
            echo "Error: unknown argument: $1" >&2
            exit 2
            ;;
    esac
done

NATIVE_DLL="__NATIVE_DLL__"
BIN_TARGET="${PREFIX}/bin/dcuo-companion"
HOST_TARGET="${PREFIX}/libexec/dcuo-companion/native/dcuo-native-host.exe"
DLL_TARGET="${PREFIX}/libexec/dcuo-companion/native/${NATIVE_DLL}"
DESKTOP_TARGET="${PREFIX}/share/applications/dcuo-companion.desktop"
ICON_TARGET="${PREFIX}/share/icons/hicolor/scalable/apps/dcuo-companion.svg"
DOC_TARGET="${PREFIX}/share/doc/dcuo-companion"

if [ "${ACTION}" = "uninstall" ]; then
    rm -f "${BIN_TARGET}" "${HOST_TARGET}" "${DLL_TARGET}" "${DESKTOP_TARGET}" "${ICON_TARGET}"
    rm -rf "${DOC_TARGET}"
    rmdir "${PREFIX}/libexec/dcuo-companion/native" "${PREFIX}/libexec/dcuo-companion" 2>/dev/null || true
    echo "Uninstalled DCUO Companion from ${PREFIX} (user settings and maps preserved)."
    exit 0
fi

# Quote path safely for XDG Desktop Entry Exec=
quote_exec() {
    printf '%s' "$1" | sed -e 's/\\\\/\\\\\\\\/g' -e 's/"/\\\\"/g' -e 's/`/\\\\`/g' -e 's/\\$/\\\\$/g' -e 's/%/%%/g' -e 's/^/"/' -e 's/$/"/'
}

mkdir -p "${PREFIX}/bin" \\
    "${PREFIX}/libexec/dcuo-companion/native" \\
    "${PREFIX}/share/applications" \\
    "${PREFIX}/share/icons/hicolor/scalable/apps" \\
    "${DOC_TARGET}"

install -m 0755 "${SCRIPT_DIR}/bin/dcuo-companion" "${BIN_TARGET}"
install -m 0755 "${SCRIPT_DIR}/libexec/dcuo-companion/native/dcuo-native-host.exe" "${HOST_TARGET}"
install -m 0644 "${SCRIPT_DIR}/libexec/dcuo-companion/native/${NATIVE_DLL}" "${DLL_TARGET}"
install -m 0644 "${SCRIPT_DIR}/share/icons/hicolor/scalable/apps/dcuo-companion.svg" "${ICON_TARGET}"
cp -f "${SCRIPT_DIR}/share/doc/dcuo-companion/"* "${DOC_TARGET}/"
chmod 0644 "${DOC_TARGET}/"*

EXEC_VALUE=$(quote_exec "${BIN_TARGET}")
ICON_VALUE=$(printf '%s' "${ICON_TARGET}" | sed -e 's/\\\\/\\\\\\\\/g')
EXEC_VALUE="${EXEC_VALUE}" ICON_VALUE="${ICON_VALUE}" awk '
    /^Exec=/ { print "Exec=" ENVIRON["EXEC_VALUE"]; next }
    /^Icon=/ { print "Icon=" ENVIRON["ICON_VALUE"]; next }
    { print }
' "${SCRIPT_DIR}/share/applications/dcuo-companion.desktop" > "${DESKTOP_TARGET}"
chmod 0644 "${DESKTOP_TARGET}"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${PREFIX}/share/applications" >/dev/null 2>&1 || true
fi

echo "Installed DCUO Companion to ${PREFIX}"
echo "Launch from your application menu or run: ${BIN_TARGET}"
echo "SteamOS notes: ${DOC_TARGET}/steamos.md"
'''


def protocol_version():
    source = (ROOT / 'src/native_bridge_protocol.rs').read_text()
    match = re.search(r'^pub const VERSION: u32 = (\d+);$', source, re.MULTILINE)
    if not match:
        raise RuntimeError('Could not determine native bridge protocol version')
    return int(match.group(1))


def resolve_native_helpers(native_dir, abi_version):
    native_dir = native_dir.resolve(strict=True)
    host = native_dir / 'dcuo-native-host.exe'
    dll_name = f'dcuo_native_bridge_v{abi_version}.dll'
    dll = native_dir / dll_name
    if not dll.is_file():
        dll = native_dir / 'dcuo_native_bridge.dll'
    if not host.is_file() or not dll.is_file():
        raise RuntimeError(
            f'Missing native bridge helpers in {native_dir} '
            f'(need dcuo-native-host.exe and {dll_name} or dcuo_native_bridge.dll)'
        )
    return host, dll, dll_name


def copy(source, destination, mode=None):
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)
    if mode is not None:
        destination.chmod(mode)


def stage(appdir, binary, host, dll, dll_name):
    copy(binary, appdir / 'usr/bin/dcuo-companion', 0o755)
    copy(host, appdir / 'usr/libexec/dcuo-companion/native/dcuo-native-host.exe', 0o755)
    copy(dll, appdir / 'usr/libexec/dcuo-companion/native' / dll_name, 0o644)
    copy(ROOT / 'assets/dcuo-companion.desktop', appdir / 'usr/share/applications/dcuo-companion.desktop', 0o644)
    copy(ROOT / 'assets/dcuo-companion.svg', appdir / 'usr/share/icons/hicolor/scalable/apps/dcuo-companion.svg', 0o644)
    for source in DOCS:
        copy(ROOT / source, appdir / 'usr/share/doc/dcuo-companion' / Path(source).name, 0o644)


def reset_tarinfo(info):
    info.uid = 0
    info.gid = 0
    info.uname = ''
    info.gname = ''
    return info


def build_tarball(appdir, output, dll_name):
    bundle_name = f'DCUO-Companion-{VERSION}-linux-x86_64'
    artifact = output / f'{bundle_name}.tar.gz'
    install_script = INSTALL_SH.replace('__NATIVE_DLL__', dll_name)
    with tempfile.TemporaryDirectory(prefix='dcuo-tar-') as tar_work:
        bundle_root = Path(tar_work) / bundle_name
        shutil.copytree(appdir / 'usr', bundle_root)
        installer_path = bundle_root / 'install.sh'
        installer_path.write_text(install_script, newline='\n')
        installer_path.chmod(0o755)
        with tarfile.open(artifact, 'w:gz') as archive:
            entries = sorted(bundle_root.rglob('*'))
            archive.add(bundle_root, arcname=bundle_name, recursive=False, filter=reset_tarinfo)
            for entry in entries:
                arcname = f'{bundle_name}/{entry.relative_to(bundle_root).as_posix()}'
                archive.add(entry, arcname=arcname, recursive=False, filter=reset_tarinfo)
    return artifact


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('format', choices=['rpm', 'appimage', 'tarball'])
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/dcuo-companion')
    parser.add_argument('--native-dir', type=Path, default=ROOT / 'target/x86_64-pc-windows-gnu/release')
    parser.add_argument('--output', type=Path, default=ROOT / 'dist')
    args = parser.parse_args()
    abi_version = protocol_version()
    binary = args.binary.resolve(strict=True)
    host, dll, dll_name = resolve_native_helpers(args.native_dir, abi_version)
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='dcuo-package-') as temporary:
        work = Path(temporary)
        appdir = work / 'AppDir'
        stage(appdir, binary, host, dll, dll_name)
        if args.format == 'tarball':
            artifact = build_tarball(appdir, output, dll_name)
        elif args.format == 'appimage':
            deploy = work / 'linuxdeploy.AppImage'
            with urllib.request.urlopen(DEPLOY_URL, timeout=60) as response:
                deploy.write_bytes(response.read(100 * 1024 * 1024))
            if hashlib.sha256(deploy.read_bytes()).hexdigest() != DEPLOY_SHA256:
                raise RuntimeError('linuxdeploy checksum mismatch; review pinned tool before updating')
            deploy.chmod(0o755)
            artifact = output / f'DCUO-Companion-{VERSION}-x86_64.AppImage'
            env = dict(os.environ, ARCH='x86_64', APPIMAGE_EXTRACT_AND_RUN='1',
                       OUTPUT=str(artifact), VERSION=VERSION)
            # Winit loads these at runtime, so ldd alone cannot discover them.
            libraries = []
            for name in ('libX11.so.6', 'libXcursor.so.1', 'libXi.so.6',
                         'libXrandr.so.2', 'libxkbcommon.so.0', 'libxkbcommon-x11.so.0'):
                candidates = [Path(prefix) / name for prefix in
                              ('/usr/lib/x86_64-linux-gnu', '/usr/lib64', '/lib64')]
                library = next((path for path in candidates if path.is_file()), None)
                if library is None:
                    raise RuntimeError(f'Missing runtime library: {name}')
                libraries += ['--library', str(library)]
            subprocess.run([str(deploy), '--appdir', str(appdir),
                            '--executable', str(appdir / 'usr/bin/dcuo-companion'),
                            '--desktop-file', str(ROOT / 'assets/dcuo-companion.desktop'),
                            '--icon-file', str(ROOT / 'assets/dcuo-companion.svg'),
                            '--output', 'appimage', *libraries], env=env, cwd=work, check=True)
            if not artifact.is_file():
                raise RuntimeError('AppImage output missing')
        else:
            top = work / 'rpmbuild'
            for directory in ('BUILD', 'BUILDROOT', 'RPMS', 'SOURCES', 'SPECS', 'SRPMS'):
                (top / directory).mkdir(parents=True, exist_ok=True)
            doc_files = '\n'.join(
                f'%doc /usr/share/doc/dcuo-companion/{Path(source).name}'
                for source in DOCS if source != 'LICENSE'
            )
            spec = f'''Name: dcuo-companion
Version: {VERSION}
Release: 1
Summary: DC Universe Online companion
License: GPL-3.0-only
URL: https://github.com/ChrisTitusTech/dcuo-overlay
BuildArch: x86_64
Requires: glibc >= 2.35, libgcc, libX11, libXcursor, libXi, libXrandr, libxkbcommon, libxkbcommon-x11, mesa-libGL
Recommends: tesseract, tesseract-langpack-eng
AutoReqProv: no
%description
Read-only game information, local maps, feats, native combat helpers and optional Broker tools.
%install
mkdir -p %{{buildroot}}
cp -a "{appdir}/usr" %{{buildroot}}/
%files
/usr/bin/dcuo-companion
/usr/libexec/dcuo-companion/native/dcuo-native-host.exe
/usr/libexec/dcuo-companion/native/{dll_name}
/usr/share/applications/dcuo-companion.desktop
/usr/share/icons/hicolor/scalable/apps/dcuo-companion.svg
{doc_files}
%license /usr/share/doc/dcuo-companion/LICENSE
'''
            spec_path = top / 'SPECS/dcuo-companion.spec'
            spec_path.write_text(spec)
            subprocess.run(['rpmbuild', '-bb', '--define', f'_topdir {top}',
                            '--define', '__os_install_post %{nil}', str(spec_path)], check=True)
            results = list((top / 'RPMS').rglob('*.rpm'))
            if len(results) != 1:
                raise RuntimeError('Expected exactly one RPM')
            artifact = output / results[0].name
            copy(results[0], artifact)
        print(artifact)


if __name__ == '__main__':
    main()
