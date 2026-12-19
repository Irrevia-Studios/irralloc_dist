"""Validation shared by build/evidence drivers, including optimized Python."""
import hashlib
import json


def require(condition, message):
    if not condition:
        raise SystemExit(str(message))


def completed_build(directory):
    """Read configuration and library bytes bound to a completed build."""
    try:
        marker = json.loads((directory / 'build-complete.json').read_text())
        require(marker.get('complete') is True and marker.get('lto') == 'deferred-full',
                'Complete build.py with the deferred full-LTO pipeline before verification')
        library = (directory / 'libirralloc.so').read_bytes()
        config_bytes = (directory / 'configuration.json').read_bytes()
        require(marker.get('binary_sha256') == hashlib.sha256(library).hexdigest(),
                'Completed build library digest is missing or differs; rebuild before verification')
        require(marker.get('configuration_sha256') == hashlib.sha256(config_bytes).hexdigest(),
                'Completed build configuration digest is missing or differs; rebuild before verification')
        configuration = json.loads(config_bytes)
        require(isinstance(configuration, dict), 'Build configuration must be an object')
        return configuration, library, marker
    except (OSError, ValueError, AttributeError) as error:
        raise SystemExit('Complete build.py before verification: ' + str(error)) from error


def completed_configuration(directory):
    return completed_build(directory)[0]


def allocator_source_hashes(root):
    paths = {*root.glob('*.py'), root / 'build.rs', root / 'Cargo.toml', root / 'Cargo.lock'}
    for tree in ('.cargo', 'src', 'native', 'include', 'vendor'):
        paths.update((root / tree).rglob('*'))
    return {str(path.relative_to(root)): hashlib.sha256(path.read_bytes()).hexdigest()
            for path in sorted(paths) if path.is_file()}


def matching_build_source(directory, root, marker):
    """Verify the recorded inputs against the current allocator source tree."""
    try:
        recorded = (directory / 'build-source.json').read_bytes()
        require(marker.get('source_sha256') == hashlib.sha256(recorded).hexdigest(),
                'Completed build source record digest is missing or differs. Rebuild before verification.')
        source = json.loads(recorded)
        require(source.get('sha256') == allocator_source_hashes(root),
                'Allocator build inputs differ from the current source. Rebuild before verification.')
        return source
    except (OSError, ValueError, AttributeError) as error:
        raise SystemExit('Cannot confirm allocator build sources. Rebuild before verification. ' + str(error)) from error
