"""Expected allocator dependencies, explicitly pinned in the provenance ledger."""
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent


def declared_crates():
    """Return the complete name/version/path allowlist for frozen local graphs."""
    provenance = json.loads((ROOT / 'vendor/PROVENANCE.json').read_text())
    sources = provenance['repositories'] + provenance.get('snapshots', [])
    crates = [crate for repository in sources for crate in repository['crates']]
    expected = {crate['name']: crate for crate in crates}
    if len(expected) != len(crates):
        raise SystemExit('Duplicate active crate in provenance ledger')
    return expected


def versions():
    """Return exact declared versions, including active upstream support crates."""
    return {name: crate['version'] for name, crate in declared_crates().items()}
