"""Place a built Steam plugin beside a launcher for offline installation."""
import hashlib
import json
from pathlib import Path
import shutil
import sys
import tomllib

root = Path(__file__).resolve().parents[1]
src = root / "plugins/steam"
out = Path(sys.argv[1]) / "optional"
out.mkdir(parents=True, exist_ok=True)
manifest = json.loads((src / "plugin.json").read_text(encoding="utf-8"))
version = tomllib.loads((src / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
dll = out / "steam.dll"
shutil.copyfile(src / "icon.png", out / "steam.png")
shutil.copyfile(root / "target/plugins/release/steam.dll", dll)
manifest.update(id="steam", version=version, abi=1, size=dll.stat().st_size,
                sha256=hashlib.sha256(dll.read_bytes()).hexdigest())
(out / "steam.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=2), encoding="utf-8")
