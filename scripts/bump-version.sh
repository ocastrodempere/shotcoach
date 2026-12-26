#!/usr/bin/env bash
# Bump the ShotCoach version in the workspace Cargo.toml and open a CHANGELOG section.
# Usage: scripts/bump-version.sh 0.2.0
set -euo pipefail
cd "$(dirname "$0")/.."

if [ $# -ne 1 ]; then
  echo "usage: $0 <new-version> (e.g. 0.2.0)" >&2
  exit 1
fi
new="$1"
if ! printf '%s' "$new" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$'; then
  echo "invalid semver version: $new" >&2
  exit 1
fi

old=$(awk '/^\[workspace\.package\]/{f=1} f && /^version *=/{gsub(/[" ]/,"",$3); print $3; exit}' Cargo.toml)
if [ -z "$old" ]; then
  echo "could not read current version from Cargo.toml" >&2
  exit 1
fi

python - "$old" "$new" <<'PY'
import re
import sys
from datetime import date

old, new = sys.argv[1], sys.argv[2]
with open('Cargo.toml', encoding='utf-8') as f:
    text = f.read()
text = re.sub(r'(\[workspace\.package\][^\[]*?version\s*=\s*")' + re.escape(old) + r'(")', r'\g<1>' + new + r'\g<2>', text, count=1, flags=re.S)
with open('Cargo.toml', 'w', encoding='utf-8', newline='\n') as f:
    f.write(text)

with open('CHANGELOG.md', encoding='utf-8') as f:
    log = f.read()
today = date.today().isoformat()
entry = f"## [{new}] - {today}\n\n### Added\n\n- \n\n### Changed\n\n- \n\n### Fixed\n\n- \n\n"
marker = '## [Unreleased]\n\n'
if marker in log:
    log = log.replace(marker, marker + entry, 1)
else:
    log = log.replace('# Changelog\n\n', '# Changelog\n\n' + entry, 1)
log = log.replace(f'[Unreleased]: https://github.com/ocastrodempere/shotcoach/compare/v{old}...HEAD',
                  f'[Unreleased]: https://github.com/ocastrodempere/shotcoach/compare/v{new}...HEAD')
log = log.replace(f'[{old}]: https://github.com/ocastrodempere/shotcoach/releases/tag/v{old}',
                  f'[{new}]: https://github.com/ocastrodempere/shotcoach/releases/tag/v{new}\n[{old}]: https://github.com/ocastrodempere/shotcoach/releases/tag/v{old}')
with open('CHANGELOG.md', 'w', encoding='utf-8', newline='\n') as f:
    f.write(log)
PY

echo "bumped ${old} -> ${new}"
echo "next: fill CHANGELOG.md, run cargo test --workspace --release, commit, tag v${new}"
