"""Check workspace and standalone Android release metadata. Optional argument is a previous git ref."""
import subprocess
import sys
import tomllib
import xml.etree.ElementTree as ET
from pathlib import Path


def apk_version(xml):
    values = ET.fromstring(xml).attrib
    android = "{http://schemas.android.com/apk/res/android}"
    return values[android + "versionName"], int(values[android + "versionCode"])


manifest = "android/app/src/main/AndroidManifest.xml"
name, code = apk_version(Path(manifest).read_bytes())
workspace = tomllib.loads(Path("Cargo.toml").read_text())["workspace"]["package"]["version"]
native = tomllib.loads(Path("android/native/Cargo.toml").read_text())["package"]["version"]
if name != workspace or native != workspace or code <= 0:
    sys.exit(f"Version mismatch: workspace {workspace}, Android native {native}, APK {name} ({code})")
if len(sys.argv) > 1:
    old_name, old_code = apk_version(subprocess.check_output(["git", "show", f"{sys.argv[1]}:{manifest}"]))
    if code < old_code or (name != old_name and code <= old_code):
        sys.exit(f"Increase Android versionCode for the new release (previously {old_code})")
