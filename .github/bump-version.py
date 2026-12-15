"""Increment the workspace patch version and synchronize its lockfile entries."""

import re
import tomllib
from pathlib import Path

manifest = Path("Cargo.toml")
lockfile = Path("Cargo.lock")
config = manifest.read_text(encoding="utf-8")
lock = lockfile.read_text(encoding="utf-8")
pattern = r'(\[workspace\.package\]\s*\nversion = ")(\d+)\.(\d+)\.(\d+)(")'
match = re.search(pattern, config)
if match is None:
    raise SystemExit("Expected a stable MAJOR.MINOR.PATCH workspace version")

major, minor, patch = match.group(2, 3, 4)
old_version = f"{major}.{minor}.{patch}"
version = f"{major}.{minor}.{int(patch) + 1}"
for member in tomllib.loads(config)["workspace"]["members"]:
    manifest_path = Path(member) / "Cargo.toml"
    package_info = tomllib.loads(manifest_path.read_text(encoding="utf-8"))["package"]
    if package_info["version"] != {"workspace": True}:
        continue
    package = package_info["name"]
    old_entry = f'[[package]]\nname = "{package}"\nversion = "{old_version}"'
    if lock.count(old_entry) != 1:
        raise SystemExit(f"Expected one {package} lockfile entry at {old_version}")
    lock = lock.replace(old_entry, old_entry.replace(old_version, version))

config = config[:match.start(2)] + version + config[match.end(4):]
manifest.write_text(config, encoding="utf-8")
lockfile.write_text(lock, encoding="utf-8")
print(f"v{version}")
